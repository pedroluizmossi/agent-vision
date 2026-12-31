//! O pedido que o daemon recusou, que falhou ou que demorou, no log: método, rota, status, tempo e o começo do motivo.
//!
//! - **Sai a rota (`/api/tasks/{id}`), nunca a busca nem o corpo:** eles levam texto de quem usa.
//! - **Do motivo sai só o código e a frase até o primeiro `:`, sem o que está entre aspas** ([`outline`]). O resto cita o que veio no
//!   pedido: o serde repete o valor que não serviu, e uma pergunta sem resposta volta por extenso.
//! - **O nível diz se é problema:** falha do daemon e pedido sem permissão são `warn`. As outras recusas (`404`, `409`...) fazem parte do
//!   uso e saem em `info`, como o pedido lento.
//! - **A mesma recusa sai uma vez por [`REPEAT`]**, com quantas ficaram de fora: uma tela que relê a cada segundo não enche o arquivo.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use axum::body::{Body, HttpBody};
use axum::extract::{MatchedPath, Request};
use axum::http::{Method, StatusCode, header};
use axum::middleware::Next;
use axum::response::Response;

/// A partir daqui um pedido é lento.
const SLOW: Duration = Duration::from_secs(3);
const REPEAT: Duration = Duration::from_secs(60);
/// Teto do corpo que vale a pena ler atrás do motivo, e do motivo no log.
const MAX_BODY: u64 = 16 * 1024;
const MAX_REASON: usize = 160;
const MAX_PATH: usize = 120;

static SEEN: LazyLock<Mutex<Throttle>> = LazyLock::new(Mutex::default);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Verdict {
    Failed,
    Denied,
    Refused,
    Slow,
}

fn verdict(status: StatusCode, route: &str, took: Duration) -> Option<Verdict> {
    // Uma ferramenta do agent leva o tempo que precisa, e quem espera uma tarefa segura o pedido de propósito.
    let waits = route.starts_with("/mcp/") || matches!(route, "/api/hub/mcp" | "/api/tasks/wait");
    match status {
        s if s.is_server_error() => Some(Verdict::Failed),
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => Some(Verdict::Denied),
        s if s.is_client_error() => Some(Verdict::Refused),
        _ if took >= SLOW && !waits => Some(Verdict::Slow),
        _ => None,
    }
}

#[derive(Default)]
struct Throttle(HashMap<(String, u16, Verdict), (Instant, u32)>);

impl Throttle {
    /// `Some(n)`: pode sair, e `n` iguais ficaram de fora desde a última.
    fn pass(&mut self, key: (String, u16, Verdict), now: Instant) -> Option<u32> {
        match self.0.get_mut(&key) {
            Some((at, hidden)) if now.duration_since(*at) < REPEAT => {
                *hidden += 1;
                None
            }
            Some(seen) => Some(std::mem::replace(seen, (now, 0)).1),
            None => {
                self.0.insert(key, (now, 0));
                Some(0)
            }
        }
    }
}

/// Por fora de todas as camadas, para ver também o `401` do `guard` e o `404`.
pub(crate) async fn layer(req: Request, next: Next) -> Response {
    let method = method_name(req.method());
    let route = req.extensions().get::<MatchedPath>().map(|p| p.as_str().to_owned());
    let path = if route.is_none() { av_core::redaction::clip(req.uri().path(), MAX_PATH) } else { String::new() };
    let start = Instant::now();
    let response = next.run(req).await;
    let took = start.elapsed();
    let known = route.as_deref().unwrap_or("rota desconhecida");
    let Some(verdict) = verdict(response.status(), known, took) else { return response };
    // Os caminhos desconhecidos dividem uma vaga, e os métodos inventados também: quem os cria não enche a memória nem o arquivo.
    let key = (format!("{method} {known}"), response.status().as_u16(), verdict);
    let Some(hidden) = SEEN.lock().unwrap_or_else(|e| e.into_inner()).pass(key, start) else { return response };
    let (response, reason) = reason(response).await;
    let route = if route.is_some() { known } else { &path };
    let (status, ms) = (response.status().as_u16(), took.as_millis() as u64);
    let more = if hidden > 0 { format!(" (mais {hidden} iguais desde o último aviso)") } else { String::new() };
    match verdict {
        Verdict::Failed => tracing::warn!(method, route, status, ms, "o pedido falhou: {reason}{more}"),
        Verdict::Denied => tracing::warn!(method, route, status, ms, "pedido sem permissão: {reason}{more}"),
        Verdict::Refused => tracing::info!(method, route, status, ms, "pedido recusado: {reason}{more}"),
        Verdict::Slow => tracing::info!(method, route, status, ms, "pedido lento{more}"),
    }
    response
}

fn method_name(method: &Method) -> &'static str {
    match *method {
        Method::GET => "GET",
        Method::POST => "POST",
        Method::PUT => "PUT",
        Method::DELETE => "DELETE",
        Method::PATCH => "PATCH",
        Method::HEAD => "HEAD",
        Method::OPTIONS => "OPTIONS",
        _ => "outro",
    }
}

/// O que dá para gravar de um motivo: a frase até o primeiro `:`, com o que está entre aspas trocado por `…`.
fn outline(text: &str) -> String {
    let mut out = String::new();
    let mut quote = None;
    for c in text.chars() {
        match quote {
            Some(end) if c == end => {
                quote = None;
                out.push(c);
            }
            Some(_) => {}
            None if c == ':' => break,
            None => {
                out.push(c);
                quote = match c {
                    '"' | '`' => Some(c),
                    '“' => Some('”'),
                    _ => None,
                };
                if quote.is_some() {
                    out.push('…');
                }
            }
        }
    }
    av_core::redaction::clip(&out, MAX_REASON)
}

/// O começo do motivo das recusas, que são JSON curto. A resposta volta como veio.
async fn reason(response: Response) -> (Response, String) {
    let json = response.headers().get(header::CONTENT_TYPE).is_some_and(|v| v.as_bytes().starts_with(b"application/json"));
    let short = response.body().size_hint().exact().is_some_and(|size| size <= MAX_BODY);
    if response.status().is_success() || !json || !short {
        return (response, "sem motivo na resposta".into());
    }
    let (parts, body) = response.into_parts();
    let bytes = axum::body::to_bytes(body, MAX_BODY as usize).await.unwrap_or_default();
    let body = serde_json::from_slice::<serde_json::Value>(&bytes).unwrap_or_default();
    let text = match (body["error"].as_str().map(outline), body["code"].as_str()) {
        (Some(text), Some(code)) => format!("{text} ({code})"),
        (Some(text), None) => text,
        _ => "sem motivo na resposta".into(),
    };
    (Response::from_parts(parts, Body::from(bytes)), text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn so_o_que_deu_errado_ou_demorou_vai_para_o_log() {
        let fast = Duration::from_millis(5);
        assert_eq!(verdict(StatusCode::OK, "/api/tasks", fast), None);
        assert_eq!(verdict(StatusCode::NOT_FOUND, "/api/tasks/{id}", fast), Some(Verdict::Refused));
        assert_eq!(verdict(StatusCode::UNAUTHORIZED, "/api/tasks", fast), Some(Verdict::Denied));
        assert_eq!(verdict(StatusCode::BAD_GATEWAY, "/api/tasks", SLOW), Some(Verdict::Failed));
        assert_eq!(verdict(StatusCode::OK, "/api/tasks", SLOW), Some(Verdict::Slow));
        assert_eq!(verdict(StatusCode::OK, "/mcp/{task}", SLOW), None, "a ferramenta de um agent pode demorar");
        assert_eq!(verdict(StatusCode::OK, "/api/tasks/wait", SLOW), None, "esperar é o que ela faz");
    }

    #[test]
    fn do_motivo_sai_a_frase_e_nunca_o_valor_que_veio_no_pedido() {
        for (text, kept) in [
            (r#"Failed to deserialize the JSON body into the target type: invalid type: string "MENSAGEM", expected struct"#, "Failed to deserialize the JSON body into the target type"),
            (r#"falta a resposta de "qual é o CPF: 123?""#, r#"falta a resposta de "…""#),
            ("“segredo: x” não é uma das opções", "“…” não é uma das opções"),
            ("preset `chave` não existe; veja `list_agents`", "preset `…` não existe; veja `…`"),
            (r#"aspas que não fecham "SEGREDO"#, r#"aspas que não fecham "…"#),
            ("a tarefa está em andamento", "a tarefa está em andamento"),
        ] {
            assert_eq!(outline(text), kept);
        }
        assert_eq!(method_name(&Method::from_bytes(b"INVENTADO").unwrap()), "outro");
    }

    #[test]
    fn a_mesma_recusa_sai_uma_vez_por_minuto_com_a_conta() {
        let mut throttle = Throttle::default();
        let key = |status| ("GET /api/x".to_owned(), status, Verdict::Refused);
        let start = Instant::now();
        assert_eq!(throttle.pass(key(404), start), Some(0));
        assert_eq!(throttle.pass(key(404), start + Duration::from_secs(1)), None);
        assert_eq!(throttle.pass(key(409), start + Duration::from_secs(1)), Some(0), "outro status é outro aviso");
        assert_eq!(throttle.pass(key(404), start + Duration::from_secs(2)), None);
        assert_eq!(throttle.pass(key(404), start + REPEAT), Some(2));
        assert_eq!(throttle.pass(key(404), start + REPEAT * 2), Some(0));
    }

    #[tokio::test]
    async fn le_o_motivo_sem_estragar_a_resposta() {
        let refused = crate::routes::error(StatusCode::CONFLICT, "a tarefa está em andamento");
        let (response, why) = reason(refused).await;
        assert_eq!(why, "a tarefa está em andamento");
        assert_eq!(response.status(), StatusCode::CONFLICT);
        let body = axum::body::to_bytes(response.into_body(), 1024).await.unwrap();
        assert_eq!(serde_json::from_slice::<serde_json::Value>(&body).unwrap()["error"], "a tarefa está em andamento");
        assert_eq!(reason(Response::new(Body::from("x"))).await.1, "sem motivo na resposta");
    }
}
