//! Quem causou o que está rodando agora, para o uso dos plugins (ADR 0080).
//!
//! A origem acompanha a task do tokio ([`scope`]): a entrada do daemon a define (o roteador, uma vigia, um passo de
//! workflow), e quem mede só lê ([`current`]). `tokio::spawn` não a herda: um pedido que continua em outra task leva a
//! origem com [`carry`]. Sem nenhuma, é do próprio daemon. **É só para contar: nenhuma permissão depende dela.**

use std::future::Future;

use av_core::plugin_usage::UsageOrigin;
use axum::extract::Request;
use axum::middleware::Next;
use axum::response::Response;

use crate::scopes::Caller;

tokio::task_local! {
    static ORIGIN: UsageOrigin;
}

pub(crate) fn current() -> UsageOrigin {
    ORIGIN.try_with(|o| *o).unwrap_or(UsageOrigin::System)
}

pub(crate) fn scope<F: Future>(origin: UsageOrigin, work: F) -> impl Future<Output = F::Output> {
    ORIGIN.scope(origin, work)
}

/// `work` com a origem de agora, para um `tokio::spawn`.
pub(crate) fn carry<F: Future>(work: F) -> impl Future<Output = F::Output> {
    scope(current(), work)
}

/// A camada do roteador, por dentro do `guard` (que já pôs o [`Caller`]).
pub(crate) async fn layer(req: Request, next: Next) -> Response {
    let path = req.uri().path();
    let origin = match req.extensions().get::<Caller>() {
        // O MCP de uma tarefa não tem `Caller`; o das sessões do terminal chega com o token mestre.
        _ if path.starts_with("/mcp/") || path == "/api/hub/mcp" => UsageOrigin::Agent,
        Some(Caller::Master) => UsageOrigin::App,
        Some(Caller::External { .. }) => UsageOrigin::External,
        Some(Caller::Plugin { .. }) => UsageOrigin::Plugin,
        None => UsageOrigin::System,
    };
    scope(origin, next.run(req)).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_origem_so_segue_para_outra_task_com_carry() {
        assert_eq!(current(), UsageOrigin::System);
        scope(UsageOrigin::Sync, async {
            assert_eq!(current(), UsageOrigin::Sync);
            assert_eq!(tokio::spawn(async { current() }).await.unwrap(), UsageOrigin::System);
            assert_eq!(tokio::spawn(carry(async { current() })).await.unwrap(), UsageOrigin::Sync);
        })
        .await;
    }
}
