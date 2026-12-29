//! As ferramentas da orquestração direta (ADR 0076) como fonte MCP da conversa dela.
//!
//! - **Só ela recebe a fonte, e só enquanto não tem um plano aprovado** (`mcp::assemble`, por `Manager::uses_direct_tools`).
//!   O `Manager` confere o papel de novo a cada chamada.
//! - **Nada aqui aprova.** A proposta fica pendente e a chamada volta na hora. Quem responde é o usuário, pelas rotas de
//!   `routes::assistant`, que são só do token mestre.

use av_core::Manager;
use av_core::direct::{INSTRUCTIONS, TOOLS};
use futures_util::future::BoxFuture;
use serde_json::Value;
use uuid::Uuid;

use crate::tool_sources::{SourceCatalog, ToolSource, listed, text_result};

pub(crate) struct DirectSource {
    pub manager: Manager,
    /// A orquestração direta.
    pub task: Uuid,
}

impl ToolSource for DirectSource {
    fn id(&self) -> String {
        "direct".into()
    }

    fn trusted(&self) -> bool {
        true
    }

    fn catalog(&self) -> BoxFuture<'_, Result<SourceCatalog, String>> {
        Box::pin(async {
            Ok(SourceCatalog { tools: TOOLS.iter().map(listed).collect(), instructions: Some(INSTRUCTIONS.to_owned()), ..Default::default() })
        })
    }

    fn call<'a>(&'a self, tool: &'a str, arguments: &'a Value) -> BoxFuture<'a, Result<Value, crate::tool_calls::CallError>> {
        Box::pin(async move {
            let outcome = self.manager.direct_call(self.task, tool, arguments).await;
            let is_error = outcome.is_err();
            Ok(text_result(outcome.unwrap_or_else(|e| e.to_string()), is_error))
        })
    }
}
