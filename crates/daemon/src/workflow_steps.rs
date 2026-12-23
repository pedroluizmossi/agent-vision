//! A porta dos passos externos do motor de workflows ([`av_core::manager::WorkflowSteps`]), do lado do daemon.
//!
//! - **O passo `tool` vira um `tools/call` no plugin**, o mesmo pedido que um agent faz pelo MCP: o plugin não precisa
//!   saber que é um workflow. O contexto leva a execução, o passo e o projeto. Valem as regras do hospedeiro: plugin
//!   ligado e aprovado, projeto permitido e ferramentas liberadas pelo usuário (`Hosts::call_tool`).
//! - **`start` não bloqueia nem chama o `Manager` na mesma pilha**: o motor está com a trava da execução na mão. O fim
//!   volta por `spawn_blocking`.
//! - O que o plugin devolve é conteúdo não confiável: o motor o guarda com teto e o entrega a um agent entre `<data>`.
//! - `http` e `command` ainda não têm executor aqui ([`WorkflowSteps::runs`]): o workflow com um deles é recusado antes de
//!   começar.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use av_core::Manager;
use av_core::manager::{ExternalRequest, ExternalResult, ExternalStep, WorkflowSteps};
use av_core::workflows::StepKind;
use serde_json::{Value, json};
use tokio::task::AbortHandle;
use uuid::Uuid;

use crate::plugins::host::Hosts;

pub(crate) struct DaemonSteps {
    hosts: Weak<Hosts>,
    /// As chamadas em curso de cada execução, para o cancelamento.
    running: Mutex<HashMap<Uuid, Vec<AbortHandle>>>,
}

impl DaemonSteps {
    pub(crate) fn new(hosts: &Arc<Hosts>) -> Arc<Self> {
        Arc::new(Self { hosts: Arc::downgrade(hosts), running: Mutex::default() })
    }
}

/// O texto e o JSON de um resultado no formato do MCP (`content`, `structuredContent`, `isError`).
fn read(result: &Value) -> ExternalResult {
    let blocks = result["content"].as_array().into_iter().flatten();
    let text = blocks.filter_map(|block| block["text"].as_str()).collect::<Vec<_>>().join("\n");
    if result["isError"] == true {
        return ExternalResult::Failed(if text.is_empty() { "a ferramenta falhou".into() } else { text });
    }
    let json = match &result["structuredContent"] {
        Value::Null => serde_json::from_str(&text).ok(),
        value => Some(value.clone()),
    };
    ExternalResult::Tool { text, json }
}

async fn run(hosts: Weak<Hosts>, run: Uuid, step: &str, request: ExternalRequest) -> ExternalResult {
    let ExternalRequest::Tool { plugin, tool, arguments, project, timeout_secs } = request else {
        return ExternalResult::Failed("este daemon ainda não executa passos `http` e `command`".into());
    };
    let Some(hosts) = hosts.upgrade() else { return ExternalResult::Failed("o hospedeiro de plugins encerrou".into()) };
    let context = json!({ "workflow_run": run, "workflow_step": step, "project_id": project, "preset_id": null });
    let arguments = Value::Object(arguments);
    let call = hosts.call_tool(&plugin, &tool, &arguments, &context);
    match tokio::time::timeout(Duration::from_secs(timeout_secs), call).await {
        Ok(Ok(result)) => read(&result),
        Ok(Err(e)) => ExternalResult::Failed(format!("plugin {plugin}: {e}")),
        Err(_) => ExternalResult::Failed(format!("plugin {plugin}: não respondeu em {timeout_secs} s")),
    }
}

impl WorkflowSteps for DaemonSteps {
    fn start(&self, manager: &Manager, step: ExternalStep) {
        let ExternalStep { run: id, step: key, round, request } = step;
        let (manager, hosts) = (manager.clone(), self.hosts.clone());
        let task = tokio::spawn(async move {
            let result = run(hosts, id, &key, request).await;
            let _ = tokio::task::spawn_blocking(move || manager.workflow_step_finished(id, &key, round, result)).await;
        });
        let mut running = self.running.lock().unwrap();
        let calls = running.entry(id).or_default();
        calls.retain(|call| !call.is_finished());
        calls.push(task.abort_handle());
    }

    fn cancel(&self, run: Uuid) {
        for call in self.running.lock().unwrap().remove(&run).unwrap_or_default() {
            call.abort();
        }
    }

    fn runs(&self, step: &StepKind) -> bool {
        matches!(step, StepKind::Tool(_))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn le_texto_json_e_erro_da_ferramenta() {
        let text = |t: &str| json!({ "content": [{ "type": "text", "text": t }] });
        assert_eq!(read(&text("oi")), ExternalResult::Tool { text: "oi".into(), json: None });
        assert_eq!(read(&text("{\"n\":1}")), ExternalResult::Tool { text: "{\"n\":1}".into(), json: Some(json!({ "n": 1 })) });
        let both = json!({ "content": [{ "type": "text", "text": "resumo" }], "structuredContent": { "n": 2 } });
        assert_eq!(read(&both), ExternalResult::Tool { text: "resumo".into(), json: Some(json!({ "n": 2 })) });
        let failed = json!({ "content": [{ "type": "text", "text": "sem acesso" }], "isError": true });
        assert_eq!(read(&failed), ExternalResult::Failed("sem acesso".into()));
    }
}
