use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{ChildStdin, Command};

use crate::{AgentKind, ModelInfo};

pub(crate) async fn models(kind: AgentKind, program: &Path) -> Result<Vec<ModelInfo>> {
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
                omp_catalog(&payload)
            }
        }
    })
    .await
    .context("tempo limite ao listar modelos")?
}

async fn claude_models(mut command: Command) -> Result<Vec<ModelInfo>> {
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
    claude_catalog(&response["response"]["models"])
}

async fn codex_models(mut command: Command) -> Result<Vec<ModelInfo>> {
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
        models.extend(codex_catalog(&page["data"])?);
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

fn entries(models: &Value) -> Result<&Vec<Value>> {
    models.as_array().context("catálogo de modelos ausente na resposta da CLI")
}

fn text(value: &Value) -> Option<String> {
    value.as_str().map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned)
}

fn strings(value: &Value) -> Vec<String> {
    value.as_array().map(|l| l.iter().filter_map(text).collect()).unwrap_or_default()
}

fn required(model: &Value, field: &str) -> Result<String> {
    text(&model[field]).with_context(|| format!("campo {field} ausente no catálogo de modelos"))
}

/// Claude Code: `value` é o alias aceito em `--model` (`opus`, `sonnet`). A entrada `default`
/// não é um modelo; ela só diz qual modelo é o padrão (`resolvedModel`).
fn claude_catalog(models: &Value) -> Result<Vec<ModelInfo>> {
    let entries = entries(models)?;
    let default = entries
        .iter()
        .find(|m| m["value"] == "default")
        .and_then(|m| text(&m["resolvedModel"]));
    let mut marked = false;
    entries
        .iter()
        .filter(|m| m["value"] != "default")
        .map(|m| {
            let id = required(m, "value")?;
            let is_default = !marked && default.is_some() && text(&m["resolvedModel"]) == default;
            marked |= is_default;
            Ok(ModelInfo {
                name: text(&m["displayName"]).unwrap_or_else(|| id.clone()),
                description: text(&m["description"]),
                provider: None,
                default: is_default,
                efforts: strings(&m["supportedEffortLevels"]),
                default_effort: None,
                id,
            })
        })
        .collect()
}

fn codex_catalog(models: &Value) -> Result<Vec<ModelInfo>> {
    entries(models)?
        .iter()
        .filter(|m| m["hidden"] != true)
        .map(|m| {
            let id = required(m, "model")?;
            Ok(ModelInfo {
                name: text(&m["displayName"]).unwrap_or_else(|| id.clone()),
                description: text(&m["description"]),
                provider: None,
                default: m["isDefault"] == true,
                efforts: m["supportedReasoningEfforts"]
                    .as_array()
                    .map(|l| l.iter().filter_map(|e| text(&e["reasoningEffort"])).collect())
                    .unwrap_or_default(),
                default_effort: text(&m["defaultReasoningEffort"]),
                id,
            })
        })
        .collect()
}

/// Oh My Pi: `selector` é `provedor/modelo`; o mesmo modelo pode vir de vários provedores.
fn omp_catalog(payload: &Value) -> Result<Vec<ModelInfo>> {
    entries(&payload["models"])?
        .iter()
        .map(|m| {
            let id = required(m, "selector")?;
            Ok(ModelInfo {
                name: text(&m["name"]).unwrap_or_else(|| id.clone()),
                description: None,
                provider: text(&m["provider"]),
                default: false,
                efforts: strings(&m["thinking"]),
                default_effort: None,
                id,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claude_usa_nome_e_marca_o_padrao() {
        let models = claude_catalog(&json!([
            {"value": "default", "resolvedModel": "claude-opus-5-5", "displayName": "Default (recommended)"},
            {"value": "opus", "resolvedModel": "claude-opus-5-5", "displayName": "Opus 5.5", "description": "Para tudo", "supportedEffortLevels": ["low", "high"]},
            {"value": "sonnet", "resolvedModel": "claude-sonnet-5-5", "displayName": "Sonnet 5.5"},
        ]))
        .unwrap();
        assert_eq!(models.len(), 2);
        assert_eq!((models[0].id.as_str(), models[0].name.as_str(), models[0].default), ("opus", "Opus 5.5", true));
        assert_eq!(models[0].description.as_deref(), Some("Para tudo"));
        assert_eq!(models[0].efforts, ["low", "high"]);
        assert!(!models[1].default);
        assert!(models[1].efforts.is_empty());
    }

    #[test]
    fn codex_esconde_modelos_ocultos() {
        let models = codex_catalog(&json!([
            {"model": "gpt-6.2-sol", "displayName": "GPT-6.2-Sol", "isDefault": true, "hidden": false,
             "supportedReasoningEfforts": [{"reasoningEffort": "low"}, {"reasoningEffort": "high"}],
             "defaultReasoningEffort": "low"},
            {"model": "interno", "hidden": true},
            {"model": "gpt-sem-nome"},
        ]))
        .unwrap();
        let ids: Vec<_> = models.iter().map(|m| (m.id.as_str(), m.name.as_str(), m.default)).collect();
        assert_eq!(ids, [("gpt-6.2-sol", "GPT-6.2-Sol", true), ("gpt-sem-nome", "gpt-sem-nome", false)]);
        assert_eq!(models[0].efforts, ["low", "high"]);
        assert_eq!(models[0].default_effort.as_deref(), Some("low"));
    }

    #[test]
    fn omp_guarda_o_provedor() {
        let models = omp_catalog(&json!({"models": [
            {"selector": "anthropic/claude-fable-5", "name": "Claude Fable 5", "provider": "anthropic", "thinking": ["low", "max"]},
        ]}))
        .unwrap();
        assert_eq!(models[0].provider.as_deref(), Some("anthropic"));
        assert_eq!(models[0].name, "Claude Fable 5");
        assert_eq!(models[0].efforts, ["low", "max"]);
    }

    #[test]
    fn campo_obrigatorio_ausente_e_erro() {
        assert!(codex_catalog(&json!([{"displayName": "sem id"}])).is_err());
    }
}
