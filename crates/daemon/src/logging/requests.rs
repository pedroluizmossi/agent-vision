//! O pedido que o daemon recusou, que falhou ou que demorou, no log: método, rota, status, tempo e o motivo que o cliente recebeu.
//!
//! - **Sai a rota (`/api/tasks/{id}`), nunca a busca nem o corpo:** eles levam texto de quem usa.
//! - **O nível diz se é problema:** falha do daemon e pedido sem permissão são `warn`. As outras recusas (`404`, `409`...) fazem parte do
//!   uso e saem em `info`, como o pedido lento.
//! - **A mesma recusa sai uma vez por [`REPEAT`]**, com quantas ficaram de fora: uma tela que relê a cada segundo não enche o arquivo.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use axum::body::{Body, HttpBody};
use axum::extract::{MatchedPath, Request};
use axum::http::{StatusCode, header};
use axum::middleware::Next;
use axum::response::Response;

/// A partir daqui um pedido é lento.
const SLOW: Duration = Duration::from_secs(3);
const REPEAT: Duration = Duration::from_secs(60);
/// Teto do corpo que vale a pena ler atrás do motivo, e do motivo no log.
const MAX_BODY: u64 = 16 * 1024;
const MAX_REASON: usize = 300;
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
    // Uma ferramenta do agent leva o tempo que precisa.
    let waits = route.starts_with("/mcp/") || route == "/api/hub/mcp";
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
    let method = req.method().clone();
    let route = req.extensions().get::<MatchedPath>().map(|p| p.as_str().to_owned());
    let path = if route.is_none() { av_core::redaction::clip(req.uri().path(), MAX_PATH) } else { String::new() };
    let start = Instant::now();
    let response = next.run(req).await;
    let took = start.elapsed();
    let known = route.as_deref().unwrap_or("rota desconhecida");
    let Some(verdict) = verdict(response.status(), known, took) else { return response };
    // Os caminhos desconhecidos dividem uma vaga: quem os inventa não enche a memória.
    let key = (format!("{method} {known}"), response.status().as_u16(), verdict);
    let Some(hidden) = SEEN.lock().unwrap_or_else(|e| e.into_inner()).pass(key, start) else { return response };
    let (response, reason) = reason(response).await;
    let route = if route.is_some() { known } else { &path };
    let (status, ms) = (response.status().as_u16(), took.as_millis() as u64);
    let more = if hidden > 0 { format!(" (mais {hidden} iguais desde o último aviso)") } else { String::new() };
    match verdict {
        Verdict::Failed => tracing::warn!(%method, route, status, ms, "o pedido falhou: {reason}{more}"),
        Verdict::Denied => tracing::warn!(%method, route, status, ms, "pedido sem permissão: {reason}{more}"),
        Verdict::Refused => tracing::info!(%method, route, status, ms, "pedido recusado: {reason}{more}"),
        Verdict::Slow => tracing::info!(%method, route, status, ms, "pedido lento{more}"),
    }
    response
}

/// O campo `error` das recusas, que são JSON curto. A resposta volta como veio.
async fn reason(response: Response) -> (Response, String) {
    let json = response.headers().get(header::CONTENT_TYPE).is_some_and(|v| v.as_bytes().starts_with(b"application/json"));
    let short = response.body().size_hint().exact().is_some_and(|size| size <= MAX_BODY);
    if response.status().is_success() || !json || !short {
        return (response, "sem motivo na resposta".into());
    }
    let (parts, body) = response.into_parts();
    let bytes = axum::body::to_bytes(body, MAX_BODY as usize).await.unwrap_or_default();
    let text = serde_json::from_slice::<serde_json::Value>(&bytes).ok().and_then(|v| v["error"].as_str().map(str::to_owned));
    let text = text.map_or_else(|| "sem motivo na resposta".into(), |text| av_core::redaction::clip(&av_core::redaction::redact(&text), MAX_REASON));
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
