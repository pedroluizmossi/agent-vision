//! Os plugins oficiais que o daemon já traz: GitHub ([`github`]), Azure DevOps ([`azure`]),
//! webhook ([`webhook`]) e Navegador ([`browser`]).
//!
//! Eles falam o mesmo protocolo de qualquer plugin (`docs/referencia/provedores.md`): o daemon manda pedidos JSON-RPC e
//! eles respondem. A diferença é onde rodam: numa thread do daemon, por um canal em memória, porque são código do
//! próprio app (ADR 0071). Por isso não precisam de sandbox, de Python nem de aprovação.
//!
//! - **Só o protocolo.** O crate não depende do `av-core` nem do `av-daemon`: o que falta aqui falta para todo plugin.
//! - **Nenhum segredo.** O plugin pede a requisição ([`av_plugin_sdk::Context::http`]) e o daemon põe a credencial, só
//!   nos endereços de [`Official::auth`]. O token nunca chega aqui.
//! - **Nenhum processo.** As CLIs `gh` e `az` são só a fonte do login, e quem as abre é o daemon ([`Auth::Command`]). O navegador fica aberto
//!   enquanto o plugin roda ([`Official::runs_process`]): quem o abre e encerra também é o daemon.
//! - **O servidor do próprio usuário** ([`Official::server`]): onde ele está e com que login sai de uma função pura, que o
//!   daemon chama. O plugin pede um caminho dele e nunca vê o endereço nem o token.

use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};

use av_plugin_sdk::{Error, codes};
use serde_json::{Map, Value, json};

pub mod azure;
pub mod browser;
pub mod github;
mod html_markdown;
pub mod webhook;

/// Como o daemon consegue a credencial de um endereço. Vale a primeira que existir e que o serviço não recusar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Auth {
    /// Uma variável do ambiente do daemon.
    Env { var: &'static str, scheme: Scheme },
    /// A saída de um comando da CLI do serviço ([`Cli`]), sem shell.
    Command { args: Vec<String>, scheme: Scheme, without_env: &'static [&'static str] },
    /// A chave que o usuário colou no app, no chaveiro do sistema, vai inteira neste cabeçalho.
    Key { header: &'static str },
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

/// O servidor do usuário com que o plugin fala, e o login dele. Sem `Debug`: o token não vai para log por engano.
pub struct Server {
    /// Sem `/` no fim.
    pub url: String,
    pub token: String,
}

/// O que a função de [`Official::server`] lê da máquina. Os testes trocam.
pub struct Machine<'a> {
    pub env: &'a dyn Fn(&str) -> Option<String>,
    pub home: Option<PathBuf>,
    pub read: &'a dyn Fn(&Path) -> Option<String>,
}

/// Onde está o servidor, com a configuração do plugin. O erro diz o que falta, e chega ao usuário.
pub type ServerOf = fn(config: &Map<String, Value>, machine: &Machine) -> Result<Server, String>;

/// Os dois lados da conversa com o daemon.
pub type Input = Box<dyn BufRead + Send>;
pub type Output = Box<dyn Write + Send>;

/// Um plugin oficial: o manifesto, o código e de onde vem o login.
#[derive(Clone, Copy)]
pub struct Official {
    pub manifest: &'static str,
    pub schema: &'static str,
    /// `None`: o serviço não tem CLI, e o login vem de outro lugar.
    pub cli: Option<Cli>,
    /// As credenciais para um domínio, com a configuração do plugin. Vazio: o plugin não alcança o domínio.
    pub auth: fn(host: &str, config: &Map<String, Value>) -> Vec<Auth>,
    /// De quem é o login num endereço: o mesmo domínio pode atender contas diferentes (as organizações do Azure DevOps).
    pub account: fn(host: &str, path: &str) -> String,
    /// O status com que o serviço diz que o login não serve.
    pub refused: fn(status: u16) -> bool,
    /// Como o git faz login num host. `None`: o plugin não atende.
    pub git_helper: fn(host: &str, config: &Map<String, Value>) -> Option<GitHelper>,
    /// O servidor do usuário, para os pedidos `server/*`. `None`: o plugin não fala com um.
    pub server: Option<ServerOf>,
    /// O plugin pede ao daemon que rode a CLI dele (`cli/run`).
    pub runs_cli: bool,
    /// O plugin pede ao daemon um programa que fica aberto (`process/start`), encerrado junto com ele.
    pub runs_process: bool,
    /// O serviço cuja chave o usuário cola no app: o nome dela no chaveiro ([`Auth::Key`]).
    pub key: Option<&'static str>,
    run: fn(Input, Output) -> std::io::Result<()>,
}

impl Official {
    /// Atende o protocolo até o `shutdown` ou até a entrada fechar. Bloqueia: chame numa thread própria.
    pub fn run(&self, input: Input, output: Output) -> std::io::Result<()> {
        (self.run)(input, output)
    }
}

/// Todos, na ordem da tela.
pub const ALL: &[Official] = &[github::OFFICIAL, azure::OFFICIAL, webhook::OFFICIAL, browser::OFFICIAL];

// ------------------------------------------------------------- ferramentas

/// Uma ferramenta para `tools/list`. `read`: só consulta, e por isso também vai para a tarefa que só lê.
pub(crate) fn tool(name: &str, description: &str, read: bool, properties: Value, required: &[&str]) -> Value {
    json!({
        "name": name,
        "description": description,
        "inputSchema": { "type": "object", "properties": properties, "required": required, "additionalProperties": false },
        "annotations": { "readOnlyHint": read },
    })
}

/// O resultado de uma ferramenta no formato do MCP. O que o serviço recusou é erro da ferramenta, que o agent lê; o que falhou
/// no caminho até ele continua erro do protocolo.
pub(crate) fn tool_result(result: Result<Value, Error>) -> Result<Value, Error> {
    match result {
        Ok(value) => {
            let text = serde_json::to_string_pretty(&value).unwrap_or_default();
            Ok(json!({ "content": [{ "type": "text", "text": text }], "structuredContent": value, "isError": false }))
        }
        Err(e) if e.code > 0 => Ok(tool_error(&e.message)),
        Err(e) => Err(e),
    }
}

pub(crate) fn tool_error(message: &str) -> Value {
    json!({ "content": [{ "type": "text", "text": message }], "isError": true })
}

/// Faz `work` em cada item, com até `workers` ao mesmo tempo, e devolve na ordem deles. Quem termina pega o próximo: um item lento
/// não segura os outros. `None`: aquele parou no meio.
pub(crate) fn spread<T: Sync, R: Send>(items: &[T], workers: usize, work: impl Fn(&T) -> R + Sync) -> Vec<Option<R>> {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let next = AtomicUsize::new(0);
    let mut out: Vec<Option<R>> = items.iter().map(|_| None).collect();
    std::thread::scope(|scope| {
        let worker = || {
            let mut done = Vec::new();
            while let Some((at, item)) = Some(next.fetch_add(1, Ordering::Relaxed)).and_then(|at| Some((at, items.get(at)?))) {
                done.push((at, std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work(item))).ok()));
            }
            done
        };
        let running: Vec<_> = (0..workers.min(items.len())).map(|_| scope.spawn(worker)).collect();
        for (at, found) in running.into_iter().flat_map(|run| run.join().unwrap_or_default()) {
            out[at] = found;
        }
    });
    out
}

/// O número de um item, como o agent o escreveu: `12`, `"12"`, `"#12"` ou `"!12"` (como o Azure DevOps cita um pull request).
pub(crate) fn item_id(arguments: &Value) -> Result<String, Error> {
    let id = match &arguments["number"] {
        Value::String(text) => text.trim().trim_start_matches(['#', '!']).to_owned(),
        Value::Number(number) => number.to_string(),
        _ => String::new(),
    };
    let valid = !id.is_empty() && id.len() <= 20 && id.bytes().all(|b| b.is_ascii_digit());
    if valid { Ok(id) } else { Err(invalid("informe o número do item em `number`")) }
}

/// Um texto obrigatório dos argumentos.
pub(crate) fn required<'a>(arguments: &'a Value, key: &str) -> Result<&'a str, Error> {
    arguments[key].as_str().filter(|text| !text.trim().is_empty()).ok_or_else(|| invalid(format!("`{key}` não pode ficar vazio")))
}

/// O item de uma resposta `work_items/get`, que vem nulo quando não existe.
pub(crate) fn found(reply: Value) -> Result<Value, Error> {
    match &reply["item"] {
        Value::Null => Err(Error::with_code(codes::NOT_FOUND, "item não encontrado")),
        item => Ok(item.clone()),
    }
}

/// O pedido não serve; a mensagem chega ao usuário.
pub(crate) fn invalid(message: impl Into<String>) -> av_plugin_sdk::Error {
    av_plugin_sdk::Error::with_code(av_plugin_sdk::codes::INVALID, message)
}

/// Os hosts de um campo de texto da configuração, separados por vírgula. O endereço colado do navegador
/// (`https://git.empresa.com/`) vale como o host dele. O daemon lê com esta mesma função.
pub fn hosts_in(text: &str) -> Vec<String> {
    let host = |part: &str| {
        let part = part.trim().to_ascii_lowercase();
        let part = part.strip_prefix("https://").or_else(|| part.strip_prefix("http://")).unwrap_or(&part);
        part.split('/').next().unwrap_or_default().to_owned()
    };
    text.split(',').map(host).filter(|host| !host.is_empty()).collect()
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

#[test]
fn hosts_colados_como_endereco_valem() {
    assert_eq!(hosts_in(" https://Git.Empresa.com/ ,http://a.com/time/app, b.com,, https://"), ["git.empresa.com", "a.com", "b.com"]);
}

#[cfg(test)]
pub(crate) mod testing;
