//! A camada do roteador que diz de onde veio cada pedido ([`av_core::origin`]).

use av_core::plugin_usage::UsageOrigin;
use axum::extract::Request;
use axum::middleware::Next;
use axum::response::Response;

use crate::scopes::Caller;

/// Por dentro do `guard`, que já pôs o [`Caller`].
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
    av_core::origin::scope(origin, next.run(req)).await
}
