//! `http/request`: o pedido HTTP(S) que o daemon faz pelo plugin, com a credencial que o plugin não vê (ADR 0071).
//!
//! - **Só os destinos liberados.** De um plugin oficial, os domínios que ele declara; dos outros, os do manifesto (`[[http]]`), que o
//!   usuário aprova ao ligar, e a lista `http` que ele escreveu em Acessos e extensões, que vale primeiro. Aceita HTTPS na porta padrão
//!   (`api.exemplo.com`) ou, só nessa lista, HTTP em loopback na porta exata (`http://127.0.0.1:49374`, `http://localhost:49374`,
//!   `http://[::1]:49374`; sem porta, a 80), sempre sem usuário na URL.
//! - **O plugin não escolhe credencial nem cabeçalho de identidade** ([`header_allowed`]).
//! - **Redirecionamento só para o mesmo host** ([`follows`]): a credencial nunca segue para outro lugar. Um `GET` segue qualquer um;
//!   outro método, só o 307 e o 308, que mandam repetir o pedido como ele é (um repositório renomeado no GitHub).
//! - **Endereço interno** só vale para um host que o próprio usuário escreveu (um GitHub Enterprise na rede da empresa).
//! - **`{"$file": "<id>"}`** no corpo vira o conteúdo do arquivo em base64 ([`super::files`]), sem passar pelo plugin.
//! - **`form`** monta um `multipart/form-data`, o formato em que os serviços recebem arquivo ([`multipart`]). O `{"$file"}` vai inteiro, sem base64.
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

fn is_loopback_host(host: Option<&str>) -> bool {
    matches!(host, Some("127.0.0.1" | "localhost" | "[::1]"))
}

/// Origem HTTP local explicitamente aprovada (`http://127.0.0.1:49374`, `http://localhost:49374`, `http://[::1]:49374`).
/// Fixa esquema, loopback e porta exata para não abrir outros serviços da máquina. Sem porta escrita, vale só a 80: a leitura da
/// URL descarta o `:80`, que é o padrão do `http`, e não dá para distinguir as duas formas.
pub(crate) fn is_local_origin(value: &str) -> bool {
    if !value.starts_with("http://") || value.ends_with('/') {
        return false;
    }
    let Ok(url) = Url::parse(value) else { return false };
    url.scheme() == "http"
        && url.username().is_empty()
        && url.password().is_none()
        && url.path() == "/"
        && url.query().is_none()
        && url.fragment().is_none()
        && is_loopback_host(url.host_str())
}

/// Chave que casa uma URL com [`Grant::host`]: `http://host:porta` para loopback local, com a porta sempre escrita (também a 80), ou
/// só `host` para HTTPS.
pub(crate) fn grant_key(url: &Url) -> String {
    let host = url.host_str().unwrap_or_default();
    match (url.scheme(), url.port_or_known_default()) {
        ("http", Some(port)) => format!("http://{host}:{port}"),
        _ => host.to_owned(),
    }
}

fn is_domain(host: &str) -> bool {
    let label = |l: &str| !l.is_empty() && l.len() <= 63 && l.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
    host.len() <= 253 && host.contains('.') && host.split('.').all(label) && host.parse::<std::net::IpAddr>().is_err()
}

impl Scheme {
    fn check(&self) -> Result<(), String> {
        match self {
            Scheme::Header(name) if HeaderName::from_bytes(name.as_bytes()).is_err() || matches!(name.to_ascii_lowercase().as_str(), "host" | "content-length" | "transfer-encoding" | "connection") => {
                Err("cabeçalho de credencial inválido em `http`".into())
            }
            _ => Ok(()),
        }
    }
}

/// Os sites que o manifesto declara. Só domínios públicos: um serviço desta máquina, quem libera é o usuário.
pub fn validate_sites(sites: &[super::manifest::Site]) -> Result<(), String> {
    if sites.len() > MAX_GRANTS {
        return Err(format!("`http` aceita até {MAX_GRANTS} sites"));
    }
    for site in sites {
        if !is_domain(&site.host) {
            return Err(format!("site inválido em `http`: {} (use o domínio exato, em minúsculas)", super::manifest::clip(&site.host, 64)));
        }
        site.scheme.check()?;
    }
    Ok(())
}

pub fn validate(grants: &mut [Grant]) -> Result<(), String> {
    if grants.len() > MAX_GRANTS {
        return Err(format!("`http` aceita até {MAX_GRANTS} domínios"));
    }
    for grant in grants {
        if is_local_origin(&grant.host) {
            // `http://localhost` e `http://localhost:80` são a mesma liberação: guarda a forma que [`grant_key`] procura.
            if let Ok(url) = Url::parse(&grant.host) {
                grant.host = grant_key(&url);
            }
        } else if !is_domain(&grant.host) {
            return Err("domínio inválido em `http`: use o nome exato em minúsculas ou `http://127.0.0.1:<porta>`".into());
        }
        if let Some(auth) = &mut grant.auth {
            auth.source = av_core::connections::validate_credential_source(&auth.source)?;
            auth.scheme.check()?;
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

impl Credential {
    pub fn new(scheme: &Scheme, value: &str) -> Self {
        let header = |header: &str, value: String| Self { header: header.to_owned(), value: Authorization(value) };
        match scheme {
            Scheme::Bearer => header("authorization", format!("Bearer {value}")),
            Scheme::Basic => {
                let (user, password) = value.split_once(':').unwrap_or(("", value));
                header("authorization", basic(user, password))
            }
            Scheme::Header(name) => header(name, value.to_owned()),
        }
    }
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
    pub form: Option<Map<String, Value>>,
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
    matches!(name, "accept" | "content-type" | "accept-language" | "if-none-match" | "if-match" | "mcp-session-id" | "mcp-protocol-version")
        || name.starts_with("x-") && !name.starts_with("x-forwarded")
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
    let no_user = url.username().is_empty() && url.password().is_none();
    let https = url.scheme() == "https" && url.port().is_none();
    let local_http = url.scheme() == "http" && is_loopback_host(url.host_str());
    if !no_user || (!https && !local_http) || url.host_str().is_none() || request.url.len() > MAX_URL {
        return Err(RpcError::new(REFUSED, "só endereços https na porta padrão ou http local (127.0.0.1/localhost), sem usuário"));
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

/// O corpo `multipart/form-data` e o tipo dele. Cada campo é um texto, um número, um booleano, um arquivo do daemon
/// (`{"$file": id, "name": "fala.wav", "type": "audio/wav"}`) ou uma lista deles.
fn multipart(form: &Map<String, Value>, files: &Files, plugin: &str) -> Result<(Vec<u8>, HeaderValue), RpcError> {
    let bad = |field: &str| RpcError::new(INVALID_PARAMS, format!("campo inválido em `form`: {}", super::logs_safe(field)));
    // Nada aqui pode fechar as aspas nem abrir outra linha do cabeçalho.
    let plain = |text: &str| !text.is_empty() && text.len() <= 200 && !text.contains(['"', '\\']) && !text.chars().any(char::is_control);
    let boundary = format!("av-{}", uuid::Uuid::new_v4().simple());
    let mut body = Vec::new();
    // Uma lista é o mesmo campo repetido (`keywords[]`).
    let fields = form.iter().flat_map(|(name, value)| match value {
        Value::Array(list) => list.iter().map(|value| (name, value)).collect(),
        value => vec![(name, value)],
    });
    for (name, value) in fields {
        if !plain(name) {
            return Err(bad(name));
        }
        body.extend_from_slice(format!("--{boundary}\r\ncontent-disposition: form-data; name=\"{name}\"").as_bytes());
        match value {
            Value::String(text) => body.extend_from_slice(format!("\r\n\r\n{text}").as_bytes()),
            Value::Number(_) | Value::Bool(_) => body.extend_from_slice(format!("\r\n\r\n{value}").as_bytes()),
            Value::Object(file) if file.keys().all(|key| matches!(key.as_str(), "$file" | "name" | "type")) => {
                let text = |key: &str, fallback: &'static str| file.get(key).map_or(Some(fallback), Value::as_str).filter(|text| plain(text)).ok_or_else(|| bad(name));
                let (filename, kind) = (text("name", "file")?, text("type", "application/octet-stream")?);
                let bytes = file.get("$file").and_then(Value::as_str).and_then(|id| files.read(plugin, id)).ok_or_else(|| RpcError::new(INVALID_PARAMS, "arquivo desconhecido no formulário"))?;
                body.extend_from_slice(format!("; filename=\"{filename}\"\r\ncontent-type: {kind}\r\n\r\n").as_bytes());
                body.extend_from_slice(&bytes);
            }
            _ => return Err(bad(name)),
        }
        body.extend_from_slice(b"\r\n");
    }
    body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
    let kind = HeaderValue::from_str(&format!("multipart/form-data; boundary={boundary}")).expect("só letras, dígitos e hífen");
    Ok((body, kind))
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
    let body = match (&request.json, &request.form) {
        (Some(_), Some(_)) => return Err(RpcError::new(INVALID_PARAMS, "use `json` ou `form`, não os dois")),
        (None, Some(form)) => {
            let (body, kind) = multipart(form, files, plugin)?;
            headers.retain(|(name, _)| name != reqwest::header::CONTENT_TYPE);
            headers.push((reqwest::header::CONTENT_TYPE, kind));
            Some(body)
        }
        (Some(json), None) => {
            let mut json = json.clone();
            fill_files(&mut json, files, plugin)?;
            if !headers.iter().any(|(name, _)| name == reqwest::header::CONTENT_TYPE) {
                headers.push((reqwest::header::CONTENT_TYPE, HeaderValue::from_static("application/json")));
            }
            Some(json.to_string().into_bytes())
        }
        (None, None) => None,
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
fn follows(method: &reqwest::Method, status: u16, from: &Url, to: &Url) -> bool {
    (*method == reqwest::Method::GET || matches!(status, 307 | 308))
        && to.scheme() == from.scheme()
        && to.host_str() == from.host_str()
        && to.port() == from.port()
}

async fn send(call: Call) -> Result<Answer, Failure> {
    let failed = |cause: UsageOutcome, message: String| Failure { message, cause };
    let host = call.url.host_str().unwrap_or_default().to_owned();
    let https = call.url.scheme() == "https";
    let mut builder = reqwest::Client::builder().https_only(https).referer(false).timeout(TIMEOUT).connect_timeout(CONNECT_TIMEOUT).redirect(reqwest::redirect::Policy::none());
    if !https {
        builder = builder.no_proxy();
    } else if !call.trusted_host {
        let addresses = crate::remote_image::addresses(&call.url).await.map_err(|e| failed(UsageOutcome::Network, e))?;
        builder = builder.no_proxy().resolve_to_addrs(&host, &addresses);
    }
    let client = builder.build().map_err(|_| failed(UsageOutcome::Network, "não deu para abrir a conexão".to_owned()))?;
    let mut url = call.url;
    // Repetir num redirecionamento reaproveita os bytes: o corpo pode levar os arquivos de um PR.
    let body = call.body.map(axum::body::Bytes::from);
    for hop in 0..=MAX_HOPS {
        let mut request = client.request(call.method.clone(), url.clone()).header(reqwest::header::USER_AGENT, "agent-vision");
        for (name, value) in &call.headers {
            request = request.header(name, value);
        }
        if let Some(body) = &body {
            request = request.body(body.clone());
        }
        let mut response = request.send().await.map_err(|e| {
            // Nem conectou (sem internet, VPN caída) é da rede; conectou e demorou é do serviço.
            let cause = if e.is_timeout() && !e.is_connect() { UsageOutcome::Timeout } else { UsageOutcome::Network };
            failed(cause, if e.is_timeout() { format!("{host} não respondeu em {} s", TIMEOUT.as_secs()) } else { format!("não deu para falar com {host}") })
        })?;
        let next = response.status().is_redirection().then(|| response.headers().get(reqwest::header::LOCATION)?.to_str().ok()).flatten()
            .and_then(|to| url.join(to).ok())
            .filter(|to| hop < MAX_HOPS && follows(&call.method, response.status().as_u16(), &url, to));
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
    let mut out = json!({ "status": answer.status, "text": String::from_utf8_lossy(&answer.body) });
    if let Some(session) = answer.headers.get("mcp-session-id").and_then(|v| v.to_str().ok()) {
        out["headers"] = json!({ "mcp-session-id": session });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(value: Value) -> Request {
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn so_https_na_porta_padrao_ou_http_local_e_sem_usuario() {
        for url in ["http://api.x.com/", "http://10.0.0.5:49374/", "http://api.x.com:80/", "https://api.x.com:8443/", "https://u@api.x.com/", "http://u@127.0.0.1:49374/", "https://u:p@api.x.com/", "file:///etc/passwd", "x"] {
            assert!(check(&request(json!({ "method": "GET", "url": url }))).is_err(), "{url}");
        }
        assert!(check(&request(json!({ "method": "TRACE", "url": "https://api.x.com/" }))).is_err());
        assert!(check(&request(json!({ "method": "get", "url": "https://api.x.com/a?b=1" }))).is_ok());
        for url in ["http://127.0.0.1:49374/mcp", "http://localhost:49374/mcp", "http://[::1]:49374/mcp", "http://localhost/mcp", "http://localhost:80/mcp"] {
            assert!(check(&request(json!({ "method": "POST", "url": url }))).is_ok(), "{url}");
        }
    }

    #[test]
    fn quem_grava_so_repete_no_307_e_no_308_do_mesmo_host() {
        use reqwest::Method;
        let from = Url::parse("https://api.x.com/a").unwrap();
        let ok = |method: Method, status: u16, to: &str| follows(&method, status, &from, &Url::parse(to).unwrap());
        for status in [301, 302, 303, 307, 308] {
            assert!(ok(Method::GET, status, "https://api.x.com/b"), "{status}");
            assert_eq!(ok(Method::POST, status, "https://api.x.com/b"), matches!(status, 307 | 308), "{status}");
        }
        for to in ["https://outro.com/b", "http://api.x.com/b", "https://api.x.com:8443/b", "https://api.x.com.outro.com/"] {
            assert!(!ok(Method::GET, 307, to) && !ok(Method::PATCH, 307, to), "{to}");
        }
        let local = Url::parse("http://127.0.0.1:49374/mcp").unwrap();
        assert!(follows(&Method::POST, 307, &local, &Url::parse("http://127.0.0.1:49374/mcp/").unwrap()));
        assert!(!follows(&Method::GET, 307, &local, &Url::parse("http://127.0.0.1:7317/api/tasks").unwrap()));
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
    fn formulario_leva_o_arquivo_inteiro_e_nao_deixa_forjar_outro_campo() {
        let files = Files::default();
        let id = files.put("whisper", b"RIFF\x00\xff".to_vec());
        let make = |form: Value, plugin: &str| {
            let request = request(json!({ "method": "POST", "url": "https://api.x.com/", "headers": { "content-type": "text/plain" }, "form": form }));
            prepare(&request, check(&request).unwrap(), None, false, &files, plugin)
        };
        let call = make(json!({ "model": "large", "temperature": 0, "file": { "$file": id, "name": "fala.wav", "type": "audio/wav" } }), "whisper").unwrap_or_else(|e| panic!("{}", e.message));
        let [(_, kind)] = call.headers.as_slice() else { panic!("um content-type só") };
        let boundary = kind.to_str().unwrap().strip_prefix("multipart/form-data; boundary=").unwrap();
        let mut wanted = format!("--{boundary}\r\ncontent-disposition: form-data; name=\"model\"\r\n\r\nlarge\r\n--{boundary}\r\ncontent-disposition: form-data; name=\"temperature\"\r\n\r\n0\r\n--{boundary}\r\ncontent-disposition: form-data; name=\"file\"; filename=\"fala.wav\"\r\ncontent-type: audio/wav\r\n\r\n").into_bytes();
        wanted.extend_from_slice(b"RIFF\x00\xff\r\n");
        wanted.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
        assert_eq!(call.body.unwrap(), wanted);
        let repeated = String::from_utf8(make(json!({ "k[]": ["a", "b"] }), "whisper").unwrap_or_else(|e| panic!("{}", e.message)).body.unwrap()).unwrap();
        assert_eq!(repeated.matches("name=\"k[]\"").count(), 2);
        assert!(make(json!({ "file": { "$file": id } }), "outro").is_err());
        for form in [json!({ "a\"\r\nx": "1" }), json!({ "f": { "$file": id, "name": "a\"; x=\"b" } }), json!({ "f": { "$file": id, "type": "a\r\nb: c" } }), json!({ "f": [[1]] }), json!({ "f": null }), json!({ "f": { "$file": id, "outro": 1 } })] {
            assert!(make(form.clone(), "whisper").is_err(), "{form}");
        }
        let both = request(json!({ "method": "POST", "url": "https://api.x.com/", "json": {}, "form": {} }));
        assert!(prepare(&both, check(&both).unwrap(), None, false, &files, "whisper").is_err());
    }

    #[test]
    fn dominio_liberado_e_um_nome_exato_ou_origem_local() {
        let grant = |host: &str| validate(&mut [Grant { host: host.into(), auth: None }]);
        assert!(grant("empresa.atlassian.net").is_ok());
        assert!(grant("http://127.0.0.1:49374").is_ok());
        assert!(grant("http://localhost:49374").is_ok());
        assert!(grant("http://[::1]:49374").is_ok());
        for host in [
            "*.atlassian.net", "Empresa.com", "127.0.0.1", "localhost", "a.com/x", "a.com:80", "",
            "http://127.0.0.1/", "http://127.0.0.1:49374/", "http://127.0.0.1:49374/mcp",
            "http://10.0.0.5:49374", "https://127.0.0.1:49374", "http://u@127.0.0.1:49374",
            "http://10.0.0.5", "http://10.0.0.5:80", "http://localhost.evil.com", "https://localhost",
        ] {
            assert!(grant(host).is_err(), "{host}");
        }
    }

    #[test]
    fn origem_local_sem_porta_e_a_80_e_so_ela() {
        let saved = |host: &str| {
            let mut grants = [Grant { host: host.into(), auth: None }];
            validate(&mut grants).unwrap();
            let [grant] = grants;
            grant.host
        };
        let key = |url: &str| grant_key(&Url::parse(url).unwrap());
        for host in ["localhost", "127.0.0.1", "[::1]"] {
            let origin = format!("http://{host}:80");
            assert_eq!(saved(&format!("http://{host}")), origin);
            assert_eq!(saved(&origin), origin);
            assert_eq!(key(&format!("http://{host}/openapi/v1/mcp")), origin);
            assert_eq!(key(&format!("http://{host}:80/openapi/v1/mcp")), origin);
            assert_ne!(key(&format!("http://{host}:7317/api/tasks")), origin);
        }
        // Os nomes de loopback não se misturam, e o domínio público continua sem esquema nem porta.
        assert_ne!(saved("http://localhost"), saved("http://127.0.0.1"));
        assert_eq!(saved("empresa.atlassian.net"), key("https://empresa.atlassian.net/x"));
        let local = Url::parse("http://localhost/mcp").unwrap();
        assert!(follows(&reqwest::Method::POST, 307, &local, &Url::parse("http://localhost:80/mcp/").unwrap()));
        assert!(!follows(&reqwest::Method::GET, 307, &local, &Url::parse("http://localhost:7317/api/tasks").unwrap()));
    }
}
