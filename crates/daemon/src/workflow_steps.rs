//! A porta dos passos externos do motor de workflows ([`av_core::manager::WorkflowSteps`]), do lado do daemon.
//!
//! - **O passo `tool` vira um `tools/call` no plugin**, o mesmo pedido que um agent faz pelo MCP: o plugin não precisa
//!   saber que é um workflow. O contexto leva a execução, o passo e o projeto. Valem as regras do hospedeiro: plugin
//!   ligado e aprovado, projeto permitido e ferramentas liberadas pelo usuário (`Hosts::call_tool`). As dos oficiais já estão.
//! - **`start` não bloqueia nem chama o `Manager` na mesma pilha**: o motor está com a trava da execução na mão. O fim
//!   volta por `spawn_blocking`.
//! - O que o plugin devolve é conteúdo não confiável: o motor o guarda com teto e o entrega a um agent entre `<data>`.
//! - `http` e `command` ainda não têm executor aqui ([`WorkflowSteps::runs`]): o workflow com um deles é recusado antes de
//!   começar.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use av_core::Manager;
use av_core::manager::{ExternalRequest, ExternalResult, ExternalStep, WorkflowSteps};
use av_core::workflows::StepKind;
use serde_json::{Value, json};
use tokio::task::AbortHandle;
use uuid::Uuid;

use av_core::connections::ToolOutcome;

use crate::plugins::host::Hosts;
use crate::tool_calls::{Measure, json_bytes};

type RunningCalls = Arc<Mutex<HashMap<Uuid, Vec<(u64, AbortHandle)>>>>;

pub(crate) struct DaemonSteps {
    hosts: Weak<Hosts>,
    /// As chamadas em curso de cada execução, para o cancelamento.
    running: RunningCalls,
    next_call: AtomicU64,
}

impl DaemonSteps {
    pub(crate) fn new(hosts: &Arc<Hosts>) -> Arc<Self> {
        Arc::new(Self { hosts: Arc::downgrade(hosts), running: Arc::default(), next_call: AtomicU64::new(1) })
    }
}

/// Remove a chamada encerrada da execução e apaga a chave quando não sobra nenhuma.
struct CleanupGuard {
    running: RunningCalls,
    run: Uuid,
    call: u64,
}

impl Drop for CleanupGuard {
    fn drop(&mut self) {
        let mut running = self.running.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(calls) = running.get_mut(&self.run) {
            calls.retain(|(id, handle)| *id != self.call && !handle.is_finished());
            if calls.is_empty() {
                running.remove(&self.run);
            }
        }
    }
}

/// O texto e o JSON de um resultado no formato do MCP (`content`, `structuredContent`, `isError`).
fn read(result: &Value) -> ExternalResult {
    if !result.is_object() {
        return ExternalResult::Failed("a ferramenta devolveu um resultado fora do formato MCP".into());
    }
    let size = serde_json::to_vec(result).map_or(usize::MAX, |b| b.len());
    if size > crate::tool_sources::MAX_RESULT_BYTES {
        return ExternalResult::Failed(format!(
            "o resultado da ferramenta passou do limite de {} bytes ({size} bytes)",
            crate::tool_sources::MAX_RESULT_BYTES
        ));
    }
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

async fn run(manager: &Manager, hosts: Weak<Hosts>, run: Uuid, step: &str, request: ExternalRequest) -> ExternalResult {
    let ExternalRequest::Tool { plugin, tool, arguments, project, timeout_secs } = request else {
        return ExternalResult::Failed("este daemon ainda não executa passos `http` e `command`".into());
    };
    let Some(hosts) = hosts.upgrade() else { return ExternalResult::Failed("o hospedeiro de plugins encerrou".into()) };
    let context = json!({ "workflow_run": run, "workflow_step": step, "project_id": project, "preset_id": null });
    let arguments = Value::Object(arguments);
    // Cancelar a execução larga este future, e a chamada fica gravada como cancelada.
    let mut measure = Measure::start(manager, "workflow", None);
    // O nome é texto de quem escreveu o workflow: só é gravado se o plugin tem a ferramenta.
    measure.ready(&format!("plugin:{plugin}"), "");
    let call = hosts.call_tool(&plugin, &tool, &arguments, &context);
    let done = tokio::time::timeout(Duration::from_secs(timeout_secs), call).await;
    measure.answered();
    if hosts.has_tool(&plugin, &tool, &context).await {
        measure.named(&tool);
    }
    match done {
        Ok(Ok(result)) => {
            let bytes = json_bytes(&result);
            let outcome = match () {
                () if bytes > crate::tool_sources::MAX_RESULT_BYTES as u64 => ToolOutcome::TooLarge,
                () if result["isError"] == true || !result.is_object() => ToolOutcome::ToolError,
                () => ToolOutcome::Ok,
            };
            measure.finish(outcome, Some(bytes), false);
            read(&result)
        }
        Ok(Err(e)) => {
            measure.finish(e.outcome, None, false);
            ExternalResult::Failed(format!("plugin {plugin}: {e}"))
        }
        Err(_) => {
            measure.finish(ToolOutcome::Timeout, None, false);
            ExternalResult::Failed(format!("plugin {plugin}: não respondeu em {timeout_secs} s"))
        }
    }
}

impl WorkflowSteps for DaemonSteps {
    fn start(&self, manager: &Manager, step: ExternalStep) {
        let ExternalStep { run: id, step: key, round, request } = step;
        let call_id = self.next_call.fetch_add(1, Ordering::Relaxed);
        let (manager, hosts, running_ref) = (manager.clone(), self.hosts.clone(), self.running.clone());
        let mut running = self.running.lock().unwrap_or_else(|e| e.into_inner());
        let task = tokio::spawn(async move {
            let _cleanup = CleanupGuard { running: running_ref, run: id, call: call_id };
            let result = av_core::origin::scope(av_core::plugin_usage::UsageOrigin::Workflow, run(&manager, hosts, id, &key, request)).await;
            let _ = tokio::task::spawn_blocking(move || manager.workflow_step_finished(id, &key, round, result)).await;
        });
        let calls = running.entry(id).or_default();
        calls.retain(|(_, call)| !call.is_finished());
        calls.push((call_id, task.abort_handle()));
    }

    fn cancel(&self, run: Uuid) {
        for (_, call) in self.running.lock().unwrap_or_else(|e| e.into_inner()).remove(&run).unwrap_or_default() {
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

    #[test]
    fn recusa_resultado_fora_do_formato_mcp_ou_acima_do_limite() {
        for bad in [Value::Null, json!(42), json!("erro"), json!(false), json!([1, 2])] {
            match read(&bad) {
                ExternalResult::Failed(msg) => assert!(msg.contains("formato MCP"), "{bad}: {msg}"),
                other => panic!("esperava falha para {bad}, veio {other:?}"),
            }
        }
        let big = json!({ "content": [{ "type": "text", "text": "x".repeat(crate::tool_sources::MAX_RESULT_BYTES + 1) }] });
        match read(&big) {
            ExternalResult::Failed(msg) => assert!(msg.contains("limite"), "{msg}"),
            other => panic!("esperava falha por tamanho, veio {other:?}"),
        }
    }

    #[tokio::test]
    async fn limpa_entrada_de_running_ao_concluir_sem_cancelar() {
        let manager = Manager::new(av_core::Store::in_memory().unwrap()).unwrap();
        let steps = DaemonSteps { hosts: Weak::new(), running: Arc::default(), next_call: AtomicU64::new(1) };
        let run_id = Uuid::new_v4();
        steps.start(
            &manager,
            ExternalStep {
                run: run_id,
                step: "eco".into(),
                round: 0,
                request: ExternalRequest::Tool {
                    plugin: "exemplo".into(),
                    tool: "eco".into(),
                    arguments: serde_json::Map::new(),
                    project: Uuid::new_v4(),
                    timeout_secs: 5,
                },
            },
        );
        let deadline = std::time::Instant::now() + Duration::from_secs(3);
        while !steps.running.lock().unwrap().is_empty() {
            assert!(std::time::Instant::now() < deadline, "entrada vazou em running");
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert!(steps.running.lock().unwrap().is_empty());
    }
}
