use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{ChildStdin, Command};

use crate::AgentKind;

pub(crate) async fn models(kind: AgentKind, program: &Path) -> Result<Vec<String>> {
    let mut command = Command::new(program);
    command.kill_on_drop(true).stderr(Stdio::null());
    tokio::time::timeout(Duration::from_secs(8), async {
        match kind {
            AgentKind::ClaudeCode => claude_models(command).await,
            AgentKind::Codex => codex_models(command).await,
            AgentKind::Omp => {
                let output = command
                    .args(["models", "--json", "--no-extensions"])
                    .output()
                    .await?;
                ensure!(output.status.success(), "Oh My Pi saiu com {}", output.status);
                let payload: Value = serde_json::from_slice(&output.stdout)?;
                selectors(&payload["models"], "selector")
            }
        }
    })
    .await
    .context("tempo limite ao listar modelos")?
}

async fn claude_models(mut command: Command) -> Result<Vec<String>> {
    let mut child = command
        .args([
            "--safe-mode",
            "-p",
            "--input-format",
            "stream-json",
            "--output-format",
            "stream-json",
            "--verbose",
            "--no-session-persistence",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let mut input = child.stdin.take().unwrap();
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    send(
        &mut input,
        json!({
            "type": "control_request", "request_id": "models", "request": {"subtype": "initialize"},
        }),
    )
    .await?;
    let reply = receive(&mut lines, |msg| {
        msg["type"] == "control_response" && msg["response"]["request_id"] == "models"
    })
    .await?;
    let response = &reply["response"];
    ensure!(response["subtype"] == "success", "Claude Code recusou a consulta de modelos");
    let mut models = selectors(&response["response"]["models"], "value")?;
    models.retain(|model| model != "default");
    Ok(models)
}

async fn codex_models(mut command: Command) -> Result<Vec<String>> {
    let mut child = command
        .args(["app-server", "--listen", "stdio://"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let mut input = child.stdin.take().unwrap();
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    send(
        &mut input,
        json!({"id": 0, "method": "initialize", "params": {
            "clientInfo": {"name": "agent-vision", "version": env!("CARGO_PKG_VERSION")},
        }}),
    )
    .await?;
    let init = receive(&mut lines, |msg| msg["id"] == 0).await?;
    ensure!(init.get("result").is_some(), "Codex recusou a inicialização");
    send(&mut input, json!({"method": "initialized"})).await?;

    let mut models = Vec::new();
    let mut cursor = Value::Null;
    let mut id = 1;
    loop {
        send(
            &mut input,
            json!({"id": id, "method": "model/list", "params": {
                "limit": 100, "cursor": cursor,
            }}),
        )
        .await?;
        let reply = receive(&mut lines, |msg| msg["id"] == id).await?;
        let page = &reply["result"];
        models.extend(selectors(&page["data"], "model")?);
        match page["nextCursor"].as_str() {
            Some(next) => cursor = json!(next),
            None => return Ok(models),
        }
        id += 1;
    }
}

async fn send(input: &mut ChildStdin, value: Value) -> Result<()> {
    let mut line = serde_json::to_vec(&value)?;
    line.push(b'\n');
    input.write_all(&line).await?;
    Ok(())
}

async fn receive<R: tokio::io::AsyncBufRead + Unpin>(
    lines: &mut tokio::io::Lines<R>,
    matches: impl Fn(&Value) -> bool,
) -> Result<Value> {
    while let Some(line) = lines.next_line().await? {
        if let Ok(msg) = serde_json::from_str(&line)
            && matches(&msg)
        {
            return Ok(msg);
        }
    }
    anyhow::bail!("a CLI encerrou sem responder à consulta de modelos")
}

fn selectors(models: &Value, field: &str) -> Result<Vec<String>> {
    models
        .as_array()
        .context("catálogo de modelos ausente na resposta da CLI")?
        .iter()
        .map(|model| {
            model[field]
                .as_str()
                .filter(|selector| !selector.is_empty())
                .map(str::to_owned)
                .with_context(|| format!("campo {field} ausente no catálogo de modelos"))
        })
        .collect()
}
