//! As ferramentas do assistente (ADR 0039) como fonte MCP da conversa dele.
//!
//! - **Só a conversa do assistente recebe a fonte** (`mcp::assemble`, por `Manager::uses_assistant_tools`): a
//!   tarefa com a marca do daemon e sem tarefa mãe. O `Manager` confere de novo a cada chamada.
//! - **A fonte não decide nada**: a tabela, a classe de cada ferramenta, o nível, o teto por hora e a execução são
//!   de `av_core::assistant` e de `Manager::assistant_call`. Aqui só há o formato do MCP.
//! - **Mudança pendente não segura a chamada**: a ferramenta devolve "pendente" na hora, e o resultado chega ao
//!   assistente como mensagem depois do clique do usuário (`routes::assistant`).

use av_core::Manager;
use av_core::assistant::{INSTRUCTIONS, TOOLS};
use av_core::orchestration::input_schema;
use futures_util::future::BoxFuture;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::tool_sources::{SourceCatalog, ToolSource, text_result};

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
