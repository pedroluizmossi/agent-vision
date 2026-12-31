//! As ferramentas do assistente (ADR 0039) como fonte MCP da conversa dele.
//!
//! - **Só a conversa do assistente recebe a fonte** (`mcp::assemble`, por `Manager::uses_assistant_tools`): a
//!   tarefa com a marca do daemon e sem tarefa mãe. O `Manager` confere de novo a cada chamada.
//! - **A fonte não decide nada**: a tabela, a classe de cada ferramenta, o nível, o teto por hora e a execução são
//!   de `av_core::assistant` e de `Manager::assistant_call`. Aqui só há o formato do MCP.
//! - **Mudança pendente não segura a chamada**: a ferramenta devolve "pendente" na hora, e o resultado chega ao
//!   assistente como mensagem depois do clique do usuário (`routes::assistant`).
//!
//! A execução de um bot recebe outra fonte, com uma ferramenta só (ADR 0109): a `approval_request`, que grava o pedido no mesmo
//! registro e nunca executa.

use av_core::Manager;
use av_core::assistant::{APPROVAL_INSTRUCTIONS, APPROVAL_REQUEST, INSTRUCTIONS, TOOLS};
use av_core::orchestration::input_schema;
use futures_util::future::BoxFuture;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::routes::off_runtime;
use crate::tool_sources::{SourceCatalog, ToolSource, listed, text_result};

pub(crate) struct AssistantSource {
    pub manager: Manager,
    /// A conversa do assistente.
    pub task: Uuid,
}

impl ToolSource for AssistantSource {
    fn id(&self) -> String {
        "assistant".into()
    }

    fn trusted(&self) -> bool {
        true
    }

    fn catalog(&self) -> BoxFuture<'_, Result<SourceCatalog, String>> {
        Box::pin(async {
            let tools = TOOLS
                .iter()
                .map(|tool| json!({ "name": tool.name, "description": tool.doc, "inputSchema": input_schema(tool) }))
                .collect();
            Ok(SourceCatalog { tools, instructions: Some(INSTRUCTIONS.to_owned()), ..Default::default() })
        })
    }

    fn call<'a>(&'a self, tool: &'a str, arguments: &'a Value) -> BoxFuture<'a, Result<Value, crate::tool_calls::CallError>> {
        Box::pin(async move {
            if !TOOLS.iter().any(|known| known.name == tool) {
                return Err(format!("ferramenta desconhecida: {tool}").into());
            }
            let outcome = self.manager.assistant_call(self.task, tool, arguments).await;
            let is_error = outcome.is_err();
            Ok(text_result(outcome.unwrap_or_else(|e| e.to_string()), is_error))
        })
    }
}

/// O pedido de um bot ao usuário (`Manager::uses_approval_requests`).
pub(crate) struct ApprovalSource {
    pub manager: Manager,
    /// A execução do bot.
    pub task: Uuid,
}

impl ToolSource for ApprovalSource {
    fn id(&self) -> String {
        "approvals".into()
    }

    fn trusted(&self) -> bool {
        true
    }

    fn catalog(&self) -> BoxFuture<'_, Result<SourceCatalog, String>> {
        Box::pin(async {
            Ok(SourceCatalog { tools: vec![listed(&APPROVAL_REQUEST)], instructions: Some(APPROVAL_INSTRUCTIONS.to_owned()), ..Default::default() })
        })
    }

    fn call<'a>(&'a self, tool: &'a str, arguments: &'a Value) -> BoxFuture<'a, Result<Value, crate::tool_calls::CallError>> {
        Box::pin(async move {
            if tool != APPROVAL_REQUEST.name {
                return Err(format!("ferramenta desconhecida: {tool}").into());
            }
            let (manager, task, arguments) = (self.manager.clone(), self.task, arguments.clone());
            let Ok(outcome) = off_runtime(move || manager.request_approval(task, &arguments)).await else {
                return Err("o pedido foi interrompido: tente de novo".to_owned().into());
            };
            let is_error = outcome.is_err();
            Ok(text_result(outcome.unwrap_or_else(|e| e.to_string()), is_error))
        })
    }
}
