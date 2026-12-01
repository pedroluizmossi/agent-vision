//! Uma pergunta só a uma CLI de agent, fora das tarefas: o resumo do diário (`journal.rs`) e o rascunho de
//! serviço (`service_assist.rs`).
//!
//! - **Só leitura e sem orquestração:** a CLI abre pelo adapter dela com `autonomy: read_only`, sem as
//!   ferramentas do agent-vision, e leva [`av_core::adapters::TASK_ENV`] (senão alcança o MCP do terminal pelo
//!   MCP do usuário).
//! - A pasta é de quem chama: o diário usa uma pasta de dados vazia; o rascunho de serviço, a do projeto, que o
//!   modelo precisa ler.
//! - Teto de tempo, e `cancelled` é conferido enquanto a CLI roda: passou do prazo ou pediram para cancelar,
//!   o grupo de processos é encerrado.

use std::path::Path;
use std::time::Duration;

use av_core::model::AgentKind;
use av_core::{EventKind, Manager};
use serde_json::json;

/// Uma pergunta.
pub(crate) struct Ask<'a> {
    pub agent: AgentKind,
    pub model: Option<&'a str>,
    pub effort: Option<&'a str>,
    pub cwd: &'a Path,
    pub prompt: &'a str,
    pub timeout: Duration,
    /// Nome de quem pergunta, para as mensagens de erro ("a CLI do resumo...").
    pub what: &'a str,
}

/// A resposta e o que a CLI informou de custo.
pub(crate) struct CliReply {
    pub text: String,
    pub cost_usd: Option<f64>,
    pub tokens: Option<av_core::TokenUsage>,
}

/// De quanto em quanto tempo o pedido de cancelamento é conferido.
const CANCEL_POLL: Duration = Duration::from_millis(500);

/// Roda a CLI pelo adapter dela e devolve o texto final.
pub(crate) async fn ask(manager: &Manager, ask: Ask<'_>, cancelled: impl Fn() -> bool) -> anyhow::Result<CliReply> {
    let Ask { agent, model, effort, cwd, prompt, timeout, what } = ask;
    let program = manager
        .resolve_binary(agent)
        .ok_or_else(|| anyhow::anyhow!("`{}` não foi encontrado no PATH do daemon", agent.binary()))?;
    let spec: av_core::TaskSpec = serde_json::from_value(json!({
        "agent": agent, "prompt": prompt, "cwd": cwd.display().to_string(), "autonomy": "read_only", "model": model,
        "effort": effort,
    }))?;
    let invocation = av_core::adapters::build_invocation(&spec, program, &av_core::adapters::Turn::first(&spec));
    let mut command = tokio::process::Command::new(&invocation.program);
    command
        .args(&invocation.args)
        .envs(invocation.env.iter().cloned())
        .env(av_core::adapters::TASK_ENV, "1")
        .current_dir(cwd)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true);
    #[cfg(unix)]
    command.process_group(0);
    let mut child = command.spawn()?;
    if let Some(mut stdin) = child.stdin.take() {
        use tokio::io::AsyncWriteExt;
        stdin.write_all(invocation.stdin.as_bytes()).await?;
    }
    let stdout = child.stdout.take().ok_or_else(|| anyhow::anyhow!("sem saída da CLI"))?;
    let read = async {
        use tokio::io::AsyncBufReadExt;
        let mut lines = tokio::io::BufReader::new(stdout).lines();
        let mut state = av_core::adapters::ParseState::default();
        let (mut text, mut last_message, mut cost_usd, mut tokens, mut error) = (None, None, None, None::<av_core::TokenUsage>, None);
        while let Some(line) = lines.next_line().await? {
            for event in av_core::adapters::parse_line(agent, &line, &mut state) {
                match event {
                    EventKind::Message { text } => last_message = Some(text),
                    EventKind::Result { text: result, is_error, cost_usd: cost, tokens: used, .. } => {
                        if is_error {
                            error = result.clone().or(Some("a CLI terminou com erro".into()));
                        }
                        text = result.or(text);
                        cost_usd = cost.or(cost_usd);
                        tokens = used.or(tokens);
                    }
                    EventKind::Error { message } => error = Some(message),
                    _ => {}
                }
            }
        }
        anyhow::Ok((text.or(last_message), cost_usd, tokens, error))
    };
    let watch_cancel = async {
        loop {
            tokio::time::sleep(CANCEL_POLL).await;
            if cancelled() {
                break;
            }
        }
    };
    let outcome = tokio::select! {
        outcome = tokio::time::timeout(timeout, read) => Some(outcome),
        () = watch_cancel => None,
    };
    let Some(outcome) = outcome else {
        av_core::process::terminate(&mut child, Duration::from_secs(2)).await;
        anyhow::bail!("{what} foi cancelado");
    };
    let Ok(outcome) = outcome else {
        av_core::process::terminate(&mut child, Duration::from_secs(2)).await;
        anyhow::bail!("{what} passou de {}s", timeout.as_secs());
    };
    let (text, cost_usd, tokens, error) = outcome?;
    let _ = child.wait().await;
    if let Some(error) = error.filter(|_| text.is_none()) {
        anyhow::bail!("{what} falhou: {}", av_core::journal::clip(&error, 300));
    }
    let text = text.filter(|t| !t.trim().is_empty()).ok_or_else(|| anyhow::anyhow!("{what} não respondeu"))?;
    Ok(CliReply { text, cost_usd, tokens })
}
