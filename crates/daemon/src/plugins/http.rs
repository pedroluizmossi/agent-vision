//! `http/request`: o pedido HTTPS que o daemon faz pelo plugin, com a credencial que o plugin não vê (ADR 0071).
//!
//! - **Só os domínios liberados.** De um plugin oficial, os que ele declara; dos outros, a lista `http` que o usuário
//!   aprovou em Acessos e extensões. Só HTTPS na porta padrão, sem usuário na URL.
//! - **O plugin não escolhe credencial nem cabeçalho de identidade** ([`header_allowed`]).
//! - **Redirecionamento só para o mesmo host** ([`follows`]): a credencial nunca segue para outro lugar. Um `GET` segue qualquer um;
//!   outro método, só o 307 e o 308, que mandam repetir o pedido como ele é (um repositório renomeado no GitHub).
//! - **Endereço interno** só vale para um host que o próprio usuário escreveu (um GitHub Enterprise na rede da empresa).
//! - **`{"$file": "<id>"}`** no corpo vira o conteúdo do arquivo em base64 ([`super::files`]), sem passar pelo plugin.
//! - **401 com login guardado:** o login é resolvido de novo e o pedido repetido uma vez.

use std::sync::Arc;
use std::time::Duration;

use av_core::plugin_usage::UsageOutcome;
use base64::Engine;
use futures_util::future::BoxFuture;
use reqwest::Url;
use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use super::embedded::Authorization;
use super::files::Files;
use super::rpc::{INTERNAL, INVALID_PARAMS, REFUSED, RpcError};

const TIMEOUT: Duration = Duration::from_secs(60);
/// Um servidor fora da rede (a VPN caiu) não pode levar o prazo do pedido inteiro.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(8);
/// Teto da resposta em texto.
const MAX_TEXT: usize = 8 * 1024 * 1024;
/// Teto da resposta guardada em arquivo.
const MAX_SAVED: usize = 12 * 1024 * 1024;
const MAX_URL: usize = 8 * 1024;
const MAX_HOPS: usize = 3;
/// Domínios liberados por plugin.
const MAX_GRANTS: usize = 16;

/// Como a credencial entra no pedido de um plugin de fora.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scheme {
    #[default]
    Bearer,
    /// O valor é `usuário:senha`.
    Basic,
    /// O valor vai inteiro neste cabeçalho (`X-Api-Key`).
    Header(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GrantAuth {
    pub source: av_core::connections::CredentialSource,
    #[serde(default)]
    pub scheme: Scheme,
}

/// Um domínio que o usuário liberou para o plugin, com ou sem credencial.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Grant {
    pub host: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auth: Option<GrantAuth>,
}

pub fn validate(grants: &mut [Grant]) -> Result<(), String> {
    if grants.len() > MAX_GRANTS {
        return Err(format!("`http` aceita até {MAX_GRANTS} domínios"));
    }
    for grant in grants {
        let label = |l: &str| !l.is_empty() && l.len() <= 63 && l.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
        if grant.host.len() > 253 || !grant.host.contains('.') || !grant.host.split('.').all(label) || grant.host.parse::<std::net::IpAddr>().is_ok() {
            return Err("domínio inválido em `http`: use o nome exato, em minúsculas".into());
        }
        if let Some(auth) = &mut grant.auth {
            auth.source = av_core::connections::validate_credential_source(&auth.source)?;
            if let Scheme::Header(name) = &auth.scheme
                && (HeaderName::from_bytes(name.as_bytes()).is_err() || matches!(name.to_ascii_lowercase().as_str(), "host" | "content-length" | "transfer-encoding" | "connection"))
            {
                return Err("cabeçalho de credencial inválido em `http`".into());
            }
        }
    }
    Ok(())
}

pub(crate) fn basic(user: &str, password: &str) -> String {
    format!("Basic {}", base64::engine::general_purpose::STANDARD.encode(format!("{user}:{password}")))
}

/// A credencial de um pedido: o cabeçalho e o valor.
#[derive(Clone)]
pub(crate) struct Credential {
    pub header: String,
    pub value: Authorization,
}

/// O que o plugin pede.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Request {
    pub method: String,
    pub url: String,
    #[serde(default)]
    pub headers: Map<String, Value>,
    #[serde(default)]
    pub json: Option<Value>,
    #[serde(default)]
    pub save: bool,
}

/// O pedido pronto para sair, com a credencial.
pub(crate) struct Call {
    pub method: reqwest::Method,
    pub url: Url,
    pub headers: Vec<(HeaderName, HeaderValue)>,
    pub body: Option<Vec<u8>>,
    pub max: usize,
    /// O host foi escrito pelo usuário: vale mesmo num endereço interno e com o proxy da máquina.
    pub trusted_host: bool,
}

#[derive(Default)]
pub(crate) struct Answer {
    pub status: u16,
    /// Só o daemon os lê ([`super::telemetry`]): o plugin recebe o status e o corpo.
    pub headers: HeaderMap,
    pub body: Vec<u8>,
}

/// O pedido não teve resposta que servisse.
pub(crate) struct Failure {
    pub message: String,
    pub cause: UsageOutcome,
}

impl From<Failure> for RpcError {
    fn from(e: Failure) -> Self {
        RpcError::new(INTERNAL, e.message).because(e.cause)
    }
}

/// Quem manda o pedido. Os testes trocam.
pub(crate) type Sender = Arc<dyn Fn(Call) -> BoxFuture<'static, Result<Answer, Failure>> + Send + Sync>;

pub(crate) fn network() -> Sender {
    Arc::new(|call| Box::pin(send(call)))
}

fn header_allowed(name: &str) -> bool {
    matches!(name, "accept" | "content-type" | "accept-language" | "if-none-match" | "if-match") || name.starts_with("x-") && !name.starts_with("x-forwarded")
}

/// Confere o pedido e devolve o endereço.
pub(crate) fn check(request: &Request) -> Result<(reqwest::Method, Url), RpcError> {
    let method = match request.method.to_ascii_uppercase().as_str() {
        "GET" => reqwest::Method::GET,
        "POST" => reqwest::Method::POST,
        "PUT" => reqwest::Method::PUT,
        "PATCH" => reqwest::Method::PATCH,
        "DELETE" => reqwest::Method::DELETE,
        _ => return Err(RpcError::new(INVALID_PARAMS, "método HTTP não aceito")),
    };
    let url = Url::parse(&request.url).map_err(|_| RpcError::new(INVALID_PARAMS, "endereço inválido"))?;
    let plain = url.scheme() == "https" && url.port().is_none() && url.username().is_empty() && url.password().is_none();
    if !plain || url.host_str().is_none() || request.url.len() > MAX_URL {
        return Err(RpcError::new(REFUSED, "só endereços https, na porta padrão e sem usuário"));
    }
    Ok((method, url))
}

/// Troca cada `{"$file": id}` pelo conteúdo em base64.
fn fill_files(value: &mut Value, files: &Files, plugin: &str) -> Result<(), RpcError> {
    if let Some(id) = value.as_object().filter(|o| o.len() == 1).and_then(|o| o.get("$file")) {
        let bytes = id.as_str().and_then(|id| files.read(plugin, id)).ok_or_else(|| RpcError::new(INVALID_PARAMS, "arquivo desconhecido no corpo"))?;
        *value = Value::String(base64::engine::general_purpose::STANDARD.encode(bytes.as_slice()));
        return Ok(());
    }
    match value {
        Value::Array(list) => list.iter_mut().try_for_each(|v| fill_files(v, files, plugin)),
        Value::Object(map) => map.values_mut().try_for_each(|v| fill_files(v, files, plugin)),
        _ => Ok(()),
    }
}

/// Monta o pedido, já conferido, com a credencial.
pub(crate) fn prepare(
    request: &Request,
    (method, url): (reqwest::Method, Url),
    credential: Option<&Credential>,
    trusted_host: bool,
    files: &Files,
    plugin: &str,
) -> Result<Call, RpcError> {
    let mut headers = Vec::new();
    for (name, value) in &request.headers {
        let name = name.to_ascii_lowercase();
        let value = value.as_str().and_then(|v| HeaderValue::from_str(v).ok());
        match (header_allowed(&name), HeaderName::from_bytes(name.as_bytes()), value) {
            (true, Ok(name), Some(value)) => headers.push((name, value)),
            _ => return Err(RpcError::new(INVALID_PARAMS, format!("cabeçalho não aceito: {}", super::logs_safe(&name)))),
        }
    }
    let body = match &request.json {
        Some(json) => {
            let mut json = json.clone();
            fill_files(&mut json, files, plugin)?;
            if !headers.iter().any(|(name, _)| name == reqwest::header::CONTENT_TYPE) {
                headers.push((reqwest::header::CONTENT_TYPE, HeaderValue::from_static("application/json")));
            }
            Some(json.to_string().into_bytes())
        }
        None => None,
    };
    if let Some(credential) = credential {
        let bad = || RpcError::new(REFUSED, "credencial fora do formato");
        let name = HeaderName::from_bytes(credential.header.to_ascii_lowercase().as_bytes()).map_err(|_| bad())?;
        let mut value = HeaderValue::from_str(&credential.value.0).map_err(|_| bad())?;
        value.set_sensitive(true);
        // A credencial vale sobre um cabeçalho de mesmo nome que o plugin tenha mandado.
        headers.retain(|(known, _)| *known != name);
        headers.push((name, value));
    }
    Ok(Call { method, url, headers, body, max: if request.save { MAX_SAVED } else { MAX_TEXT }, trusted_host })
}

/// Repetir o pedido em `to`? 301, 302 e 303 trocariam o método de quem grava, e por isso só valem num `GET`.
fn follows(method: &reqwest::Method, status: u16, host: &str, to: &Url) -> bool {
    (*method == reqwest::Method::GET || matches!(status, 307 | 308)) && to.scheme() == "https" && to.host_str() == Some(host) && to.port().is_none()
}

async fn send(call: Call) -> Result<Answer, Failure> {
    let failed = |cause: UsageOutcome, message: String| Failure { message, cause };
    let host = call.url.host_str().unwrap_or_default().to_owned();
    let mut builder = reqwest::Client::builder().https_only(true).referer(false).timeout(TIMEOUT).connect_timeout(CONNECT_TIMEOUT).redirect(reqwest::redirect::Policy::none());
    if !call.trusted_host {
        let addresses = crate::remote_image::addresses(&call.url).await.map_err(|e| failed(UsageOutcome::Network, e))?;
        builder = builder.no_proxy().resolve_to_addrs(&host, &addresses);
    }
    let client = builder.build().map_err(|_| failed(UsageOutcome::Network, "não deu para abrir a conexão".to_owned()))?;
    let mut url = call.url;
    for hop in 0..=MAX_HOPS {
        let mut request = client.request(call.method.clone(), url.clone()).header(reqwest::header::USER_AGENT, "agent-vision");
        for (name, value) in &call.headers {
            request = request.header(name, value);
        }
        if let Some(body) = &call.body {
            request = request.body(body.clone());
        }
        let mut response = request.send().await.map_err(|e| {
            // Nem conectou (sem internet, VPN caída) é da rede; conectou e demorou é do serviço.
            let cause = if e.is_timeout() && !e.is_connect() { UsageOutcome::Timeout } else { UsageOutcome::Network };
            failed(cause, if e.is_timeout() { format!("{host} não respondeu em {} s", TIMEOUT.as_secs()) } else { format!("não deu para falar com {host}") })
        })?;
        let next = response.status().is_redirection().then(|| response.headers().get(reqwest::header::LOCATION)?.to_str().ok()).flatten()
            .and_then(|to| url.join(to).ok())
            .filter(|to| hop < MAX_HOPS && follows(&call.method, response.status().as_u16(), &host, to));
        if let Some(next) = next {
            url = next;
            continue;
        }
        let status = response.status().as_u16();
        let headers = std::mem::take(response.headers_mut());
        let mut body = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|_| failed(UsageOutcome::Network, format!("a resposta de {host} foi interrompida")))? {
            if body.len() + chunk.len() > call.max {
                return Err(failed(UsageOutcome::Service, format!("a resposta de {host} passa de {} MB", call.max >> 20)));
            }
            body.extend_from_slice(&chunk);
        }
        return Ok(Answer { status, headers, body });
    }
    Err(failed(UsageOutcome::Service, format!("{host} redireciona demais")))
}

/// A resposta como o plugin a recebe.
pub(crate) fn reply(answer: Answer, save: bool, files: &Files, plugin: &str) -> Value {
    if save && (200..300).contains(&answer.status) {
        return json!({ "status": answer.status, "text": "", "file": files.put(plugin, answer.body) });
    }
    json!({ "status": answer.status, "text": String::from_utf8_lossy(&answer.body) })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(value: Value) -> Request {
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn so_https_na_porta_padrao_e_sem_usuario() {
        for url in ["http://api.x.com/", "https://api.x.com:8443/", "https://u@api.x.com/", "https://u:p@api.x.com/", "file:///etc/passwd", "x"] {
            assert!(check(&request(json!({ "method": "GET", "url": url }))).is_err(), "{url}");
        }
        assert!(check(&request(json!({ "method": "TRACE", "url": "https://api.x.com/" }))).is_err());
        assert!(check(&request(json!({ "method": "get", "url": "https://api.x.com/a?b=1" }))).is_ok());
    }

    #[test]
    fn quem_grava_so_repete_no_307_e_no_308_do_mesmo_host() {
        use reqwest::Method;
        let ok = |method: Method, status: u16, to: &str| follows(&method, status, "api.x.com", &Url::parse(to).unwrap());
        for status in [301, 302, 303, 307, 308] {
            assert!(ok(Method::GET, status, "https://api.x.com/b"), "{status}");
            assert_eq!(ok(Method::POST, status, "https://api.x.com/b"), matches!(status, 307 | 308), "{status}");
        }
        for to in ["https://outro.com/b", "http://api.x.com/b", "https://api.x.com:8443/b", "https://api.x.com.outro.com/"] {
            assert!(!ok(Method::GET, 307, to) && !ok(Method::PATCH, 307, to), "{to}");
        }
    }

    #[test]
    fn o_plugin_nao_escolhe_a_identidade_e_a_credencial_vale() {
        let files = Files::default();
        let make = |headers: Value, credential: Option<&Credential>| {
            let request = request(json!({ "method": "GET", "url": "https://api.x.com/", "headers": headers }));
            prepare(&request, check(&request).unwrap(), credential, false, &files, "p")
        };
        for name in ["Authorization", "cookie", "Host", "X-Forwarded-For", "proxy-authorization"] {
            assert!(make(json!({ name: "x" }), None).is_err(), "{name}");
        }
        let credential = Credential { header: "X-Api-Key".into(), value: Authorization("certo".into()) };
        let call = make(json!({ "x-api-key": "errado", "accept": "text/plain" }), Some(&credential)).unwrap();
        let sent: Vec<_> = call.headers.iter().map(|(n, v)| (n.as_str(), v.to_str().unwrap())).collect();
        assert_eq!(sent, [("accept", "text/plain"), ("x-api-key", "certo")]);
        assert!(call.headers.last().unwrap().1.is_sensitive());
    }

    #[test]
    fn arquivo_por_referencia_so_do_proprio_plugin() {
        let files = Files::default();
        let id = files.put("github", b"oi".to_vec());
        let request = request(json!({ "method": "POST", "url": "https://api.x.com/", "json": { "content": { "$file": id }, "n": 1 } }));
        let body = |plugin: &str| prepare(&request, check(&request).unwrap(), None, false, &files, plugin).map(|c| String::from_utf8(c.body.unwrap()).unwrap());
        assert_eq!(body("github").unwrap(), r#"{"content":"b2k=","n":1}"#);
        assert!(body("outro").is_err());
    }

    #[test]
    fn dominio_liberado_e_um_nome_exato() {
        let grant = |host: &str| validate(&mut [Grant { host: host.into(), auth: None }]);
        assert!(grant("empresa.atlassian.net").is_ok());
        for host in ["*.atlassian.net", "Empresa.com", "127.0.0.1", "localhost", "a.com/x", "a.com:80", ""] {
            assert!(grant(host).is_err(), "{host}");
        }
    }
}
