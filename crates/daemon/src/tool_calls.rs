//! Mede cada chamada de ferramenta que passa pelo daemon e a guarda na tabela `tool_calls`.
//!
//! - **A chamada abandonada também é gravada.** Quando a CLI desiste, a conexão fecha e o future do pedido é largado: o
//!   [`Measure`] ainda vivo grava `canceled`, com o tempo até ali. Sem isso, a mais lenta de todas some da média.
//! - **O catálogo é medido à parte** ([`Measure::ready`]): ele é montado a cada mensagem, e uma fonte lenta atrasa a chamada de
//!   qualquer outra.
//! - **Nome que o modelo inventou não é gravado:** a ferramenta desconhecida entra como [`UNKNOWN`], sem nome.

use std::time::{Duration, Instant};

use av_core::Manager;
use av_core::connections::{ToolCallRecord, ToolOutcome};
use uuid::Uuid;

use crate::plugins::rpc;


/// A fonte de uma ferramenta que não está no catálogo de quem chamou.
pub(crate) const UNKNOWN: &str = "unknown";
/// A fonte de uma chamada abandonada antes de o catálogo ficar pronto: não se sabe ainda de quem ela era.
pub(crate) const CATALOG: &str = "catalog";

/// Por que uma chamada não teve resultado. A mensagem vai para o agent; a medição só guarda o `outcome`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CallError {
    pub message: String,
    pub outcome: ToolOutcome,
}

impl CallError {
    pub(crate) fn new(outcome: ToolOutcome, message: impl Into<String>) -> Self {
        Self { message: message.into(), outcome }
    }
}

/// Um texto sem mais nada é o daemon dizendo que não: fonte desligada, projeto fora da lista, nome que não existe.
impl From<String> for CallError {
    fn from(message: String) -> Self {
        Self::new(ToolOutcome::Refused, message)
    }
}

impl From<&str> for CallError {
    fn from(message: &str) -> Self {
        message.to_owned().into()
    }
}

impl std::fmt::Display for CallError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl From<crate::mcp_client::McpError> for CallError {
    fn from(e: crate::mcp_client::McpError) -> Self {
        use crate::mcp_client::ErrorKind;
        let outcome = match e.kind {
            _ if matches!(e.status, Some(401 | 403)) => ToolOutcome::Login,
            ErrorKind::MissingToken => ToolOutcome::Login,
            ErrorKind::Timeout => ToolOutcome::Timeout,
            ErrorKind::TooLarge => ToolOutcome::TooLarge,
            ErrorKind::Rpc => ToolOutcome::ToolError,
            ErrorKind::Transport | ErrorKind::Http | ErrorKind::SessionExpired | ErrorKind::Protocol => ToolOutcome::Transport,
        };
        Self::new(outcome, e.message)
    }
}

/// O erro de um processo que fala JSON-RPC com o daemon (plugin ou servidor MCP stdio).
impl From<crate::plugins::rpc::RpcError> for CallError {
    fn from(e: crate::plugins::rpc::RpcError) -> Self {
        let outcome = match e.code {
            rpc::TIMEOUT => ToolOutcome::Timeout,
            rpc::CLOSED => ToolOutcome::Transport,
            rpc::BUSY | rpc::REFUSED => ToolOutcome::Refused,
            _ => ToolOutcome::ToolError,
        };
        Self::new(outcome, e.message)
    }
}

/// O resultado de uma chamada, com o que se mede dele.
pub(crate) struct Called {
    pub result: serde_json::Value,
    pub outcome: ToolOutcome,
    /// O tamanho do resultado em JSON. Do que passou do teto, o que chegou, e não o aviso que foi ao agent.
    pub bytes: u64,
    pub cut: bool,
}

#[cfg(test)]
impl std::ops::Index<&str> for Called {
    type Output = serde_json::Value;
    fn index(&self, key: &str) -> &serde_json::Value {
        &self.result[key]
    }
}

/// O tamanho de um valor em JSON, sem montar o texto.
pub(crate) fn json_bytes(value: &impl serde::Serialize) -> u64 {
    struct Count(u64);
    impl std::io::Write for Count {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0 += buf.len() as u64;
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut count = Count(0);
    serde_json::to_writer(&mut count, value).map_or(u64::MAX, |()| count.0)
}

/// Uma chamada em andamento. Largada sem [`Measure::finish`], é gravada como cancelada.
pub(crate) struct Measure {
    manager: Manager,
    /// `None` depois de gravada.
    record: Option<ToolCallRecord>,
    started: Instant,
    /// Quanto a chamada levou, se ela já acabou e a medida ainda não.
    took: Option<Duration>,
}

impl Measure {
    /// `origin`: `task`, `terminal` ou `workflow`.
    pub(crate) fn start(manager: &Manager, origin: &str, task_id: Option<Uuid>) -> Self {
        let record = ToolCallRecord {
            origin: origin.to_owned(),
            task_id,
            source: CATALOG.to_owned(),
            tool: String::new(),
            ms: 0,
            catalog_ms: 0,
            outcome: ToolOutcome::Canceled,
            bytes: None,
            cut: false,
        };
        Self { manager: manager.clone(), record: Some(record), started: Instant::now(), took: None }
    }

    /// O catálogo ficou pronto e a chamada começa agora.
    pub(crate) fn ready(&mut self, source: &str, tool: &str) {
        if let Some(record) = &mut self.record {
            record.catalog_ms = millis(self.started.elapsed());
            (record.source, record.tool) = (source.to_owned(), tool.to_owned());
        }
        self.started = Instant::now();
    }

    /// A chamada acabou agora: o que vier antes do [`Measure::finish`] não conta no tempo dela.
    pub(crate) fn answered(&mut self) {
        self.took = Some(self.started.elapsed());
    }

    /// O nome da ferramenta, quando só se soube dele depois.
    pub(crate) fn named(&mut self, tool: &str) {
        if let Some(record) = &mut self.record {
            record.tool = tool.to_owned();
        }
    }

    pub(crate) fn finish(mut self, outcome: ToolOutcome, bytes: Option<u64>, cut: bool) {
        self.save(outcome, bytes, cut);
    }

    fn save(&mut self, outcome: ToolOutcome, bytes: Option<u64>, cut: bool) {
        let Some(mut record) = self.record.take() else { return };
        let took = millis(self.took.unwrap_or_else(|| self.started.elapsed()));
        // Abandonada ainda no catálogo: o tempo todo foi dele.
        if record.source == CATALOG { record.catalog_ms = took } else { record.ms = took }
        (record.outcome, record.bytes, record.cut) = (outcome, bytes, cut);
        let manager = self.manager.clone();
        // Grava no banco, fora do runtime. Num `Drop` fora dele (o daemon encerrando), não há onde gravar.
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            runtime.spawn_blocking(move || manager.record_tool_call(&record));
        }
    }
}

impl Drop for Measure {
    fn drop(&mut self) {
        self.save(ToolOutcome::Canceled, None, false);
    }
}

fn millis(time: Duration) -> u64 {
    u64::try_from(time.as_millis()).unwrap_or(u64::MAX)
}
