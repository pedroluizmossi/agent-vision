//! Rascunho de serviço com uma pergunta à CLI do agent na pasta do projeto.
//!
//! - **Só leitura e sem orquestração:** a CLI abre pelo adapter dela com `autonomy: read_only`, sem as
//!   ferramentas do agent-vision, e leva [`av_core::adapters::TASK_ENV`] (senão alcança o MCP do terminal pelo
//!   MCP do usuário).
//! - Teto de tempo, e `cancelled` é conferido enquanto a CLI roda: passou do prazo ou pediram para cancelar,
//!   o grupo de processos é encerrado. A escrita do prompt na entrada padrão também conta no prazo.
//! - A saída é lida com teto por linha ([`MAX_LINE_BYTES`]); linha maior é descartada.
//! - O custo devolvido já vem resolvido: o que a CLI informou ou, sem ele, o preço do modelo aplicado aos
//!   tokens.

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
    /// Conta do Claude Code; `None`: a principal.
    pub account: Option<&'a str>,
    pub cwd: &'a Path,
    pub prompt: &'a str,
    pub timeout: Duration,
    /// Nome de quem pergunta, para as mensagens de erro ("a CLI do resumo...").
    pub what: &'a str,
}

/// A resposta e o custo dela.
pub(crate) struct CliReply {
    pub text: String,
    /// O custo que a CLI informou; sem ele, o preço do modelo escolhido aplicado aos tokens, se conhecido.
    pub cost_usd: Option<f64>,
}

/// De quanto em quanto tempo o pedido de cancelamento é conferido.
const CANCEL_POLL: Duration = Duration::from_millis(500);

/// Quanto esperar a CLI sair depois de fechar a saída; passado isso, ela é encerrada e a resposta vale.
const EXIT_WAIT: Duration = Duration::from_secs(5);

/// Teto de uma linha da saída da CLI; o que passa é descartado.
const MAX_LINE_BYTES: usize = 8 << 20;

/// Roda a CLI pelo adapter dela e devolve o texto final.
pub(crate) async fn ask(manager: &Manager, ask: Ask<'_>, cancelled: impl Fn() -> bool) -> anyhow::Result<CliReply> {
    let Ask { agent, model, effort, account, cwd, prompt, timeout, what } = ask;
    let program = manager
        .resolve_binary(agent)
        .ok_or_else(|| anyhow::anyhow!("`{}` não foi encontrado no PATH do daemon", agent.binary()))?;
    let spec: av_core::TaskSpec = serde_json::from_value(json!({
        "agent": agent, "prompt": prompt, "cwd": cwd.display().to_string(), "autonomy": "read_only", "model": model,
        "effort": effort, "account": account,
    }))?;
    let turn = av_core::adapters::Turn { code_mode: manager.new_session_code_mode(agent), ..av_core::adapters::Turn::first(&spec) };
    let invocation = av_core::adapters::build_invocation(&spec, program, &turn);
    let mut command = tokio::process::Command::from(av_core::process::agent_command(&invocation.program));
    command
        .args(&invocation.args)
        .envs(invocation.env.iter().cloned())
        .env(av_core::adapters::TASK_ENV, "1")
        .current_dir(cwd)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true);
    if let Some(home) = manager.account_home(&spec)? {
        for (name, value) in av_core::adapters::of(agent).account_env(&home) {
            match value {
                Some(value) => command.env(name, value),
                None => command.env_remove(name),
            };
        }
    }
    let mut child = av_core::process::spawn_agent(&mut command)?;
    let stdin = child.stdin.take();
    let stdout = child.stdout.take().ok_or_else(|| anyhow::anyhow!("sem saída da CLI"))?;
    let write = async {
        if let Some(mut stdin) = stdin {
            use tokio::io::AsyncWriteExt;
            stdin.write_all(invocation.stdin.as_bytes()).await?;
        }
        anyhow::Ok(())
    };
    let read = async {
        let mut lines = av_core::process::CappedLines::new(stdout, MAX_LINE_BYTES);
        let mut state = av_core::adapters::ParseState::default();
        let (mut text, mut last_message, mut cost_usd, mut tokens, mut error) = (None, None, None, None::<av_core::TokenUsage>, None);
        // O último `result` foi de erro: o texto dele é a mensagem de erro, não a resposta.
        let mut failed = false;
        while let Some(line) = lines.next_line().await? {
            let av_core::process::Line::Text(line) = line else { continue };
            for event in av_core::adapters::parse_line(agent, &line, &mut state) {
                match event {
                    EventKind::Message { text } => last_message = Some(text),
                    EventKind::Result { text: result, is_error, cost_usd: cost, tokens: used, .. } => {
                        failed = is_error;
                        if is_error {
                            error = result.or(Some("a CLI terminou com erro".into()));
                        } else {
                            text = result.or(text);
                        }
                        cost_usd = cost.or(cost_usd);
                        tokens = used.or(tokens);
                    }
                    EventKind::Error { message } => error = Some(message),
                    _ => {}
                }
            }
        }
        let error = error.filter(|_| failed || text.is_none() && last_message.is_none());
        anyhow::Ok((text.or(last_message), cost_usd, tokens, error))
    };
    // A escrita e a leitura correm juntas e dentro do prazo: uma CLI que não lê a entrada não prende o daemon.
    let run = async {
        let (written, read) = tokio::join!(write, read);
        let reply = read?;
        // A CLI que sai sem ler o pedido fecha a entrada: se ela disse o motivo, ele vale mais que o "Broken pipe".
        if reply.0.is_none() && reply.3.is_none() {
            written?;
        }
        anyhow::Ok(reply)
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
        outcome = tokio::time::timeout(timeout, run) => Some(outcome),
        () = watch_cancel => None,
    };
    let Some(outcome) = outcome else {
        child.terminate(Duration::from_secs(2)).await;
        anyhow::bail!("{what} foi cancelado");
    };
    let Ok(outcome) = outcome else {
        child.terminate(Duration::from_secs(2)).await;
        anyhow::bail!("{what} passou de {}s", timeout.as_secs());
    };
    let (text, cost_usd, tokens, error) = outcome?;
    if tokio::time::timeout(EXIT_WAIT, child.wait()).await.is_err() {
        child.terminate(Duration::from_secs(2)).await;
    }
    if let Some(error) = error {
        anyhow::bail!("{what} falhou: {}", av_core::redaction::clip(&error, 300));
    }
    let text = text.filter(|t| !t.trim().is_empty()).ok_or_else(|| anyhow::anyhow!("{what} não respondeu"))?;
    // Custo que a CLI informou; sem ele, o do preço do modelo escolhido, se conhecido.
    let cost_usd = match (cost_usd, model, tokens) {
        (Some(cost), _, _) => Some(cost),
        (None, Some(model), Some(tokens)) => {
            manager.model_price(agent, model).await.map(|price| price.cost(&tokens))
        }
        _ => None,
    };
    Ok(CliReply { text, cost_usd })
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn ask_script(script: &str, prompt: &str) -> anyhow::Result<CliReply> {
        let dir = tempfile::tempdir().unwrap();
        let bin = av_fake_cli::sh(&dir.path().join("claude"), script);
        let manager = Manager::with_binaries(av_core::Store::in_memory().unwrap(), [(AgentKind::ClaudeCode, bin)].into()).unwrap();
        let question = Ask {
            agent: AgentKind::ClaudeCode,
            model: None,
            effort: None,
            account: None,
            cwd: dir.path(),
            prompt,
            timeout: Duration::from_secs(30),
            what: "a CLI do teste",
        };
        ask(&manager, question, || false).await
    }

    #[tokio::test]
    async fn cli_que_sai_sem_ler_o_pedido_mostra_o_motivo_dela() {
        let script = r#"exec 0<&-
echo '{"type":"result","subtype":"error_during_execution","is_error":true,"result":"entre na conta"}'
exit 1"#;
        // Maior que o buffer do pipe: a escrita só acaba com o erro.
        let error = ask_script(script, &"x".repeat(1 << 20)).await.err().unwrap().to_string();
        assert!(error.contains("entre na conta"), "{error}");
    }

    /// Só no Unix: no Windows, o lançador da CLI falsa segura a saída aberta até o script acabar.
    #[cfg(unix)]
    #[tokio::test]
    async fn cli_que_responde_e_nao_sai_nao_prende_a_resposta() {
        let script = r#"cat > /dev/null
echo '{"type":"result","subtype":"success","is_error":false,"result":"pronto"}'
exec 1>&-
sleep 60"#;
        let reply = tokio::time::timeout(Duration::from_secs(20), ask_script(script, "oi")).await.expect("a CLI prendeu a resposta").unwrap();
        assert_eq!(reply.text, "pronto");
    }
}
