//! `av plugin check --run`: abre o plugin **no sandbox de verdade** ([`crate::sandbox::command`], o mesmo
//! caminho do hospedeiro) e faz `initialize`, `tools/list` (se ele oferece ferramentas) e `shutdown`,
//! relatando o que falhou.
//!
//! - **Sem sandbox, não roda:** o relatório diz por quê e a CLI sai com erro. Não há caminho sem ele.
//! - **Numa cópia:** a pasta vai para uma pasta temporária (`<tmp>/av-plugin-check-*/<id>`, com a `data/`
//!   dentro, como a instalada), copiada sem seguir links; a pasta de origem não ganha nada. A cópia some no fim.
//! - **Sem daemon:** a ponte `api`, os pedidos HTTPS e a leitura de arquivos respondem erro (`-32003`) e ficam registrados no
//!   relatório; `log` e a saída de erro também.
//! - O processo é encerrado por [`crate::sandbox::stop`] em todo caminho.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use av_core::process::{CappedLines, Line};
use futures_util::future::BoxFuture;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use super::super::manifest;
use super::super::rpc::{self, Handler, RpcError};
use super::install::copy_tree;
use crate::sandbox::{self, Availability, SandboxSpec};

/// Prazos do `check --run` (os do hospedeiro).
const INIT: Duration = Duration::from_secs(10);
const TOOLS: Duration = Duration::from_secs(10);
const SHUTDOWN: Duration = Duration::from_secs(2);
const STOP_GRACE: Duration = Duration::from_secs(3);
/// Linhas guardadas da saída de erro e do `log`.
const MAX_LINES: usize = 200;
/// Teto de uma linha da saída de erro.
const STDERR_LINE: usize = 16 * 1024;

/// Um passo do `check --run`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Step {
    /// `sandbox`, `initialize`, `tools/list` ou `shutdown`.
    pub name: String,
    pub ok: bool,
    pub detail: String,
    pub millis: u64,
}

/// Relatório do `check --run`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CheckReport {
    pub steps: Vec<Step>,
    /// A saída de erro do processo, linha a linha.
    pub stderr: Vec<String>,
    /// O que o plugin mandou pelo método `log` e os pedidos `api` que ele tentou.
    pub log: Vec<String>,
}

impl CheckReport {
    pub fn ok(&self) -> bool {
        !self.steps.is_empty() && self.steps.iter().all(|s| s.ok)
    }

    fn step(&mut self, name: &str, ok: bool, detail: impl Into<String>, started: Instant) {
        // O detalhe cita o que o plugin respondeu (nome, ferramentas, erro): vai limpo para o terminal.
        let detail = super::printable(&detail.into());
        self.steps.push(Step { name: name.into(), ok, detail, millis: started.elapsed().as_millis() as u64 });
    }
}

/// Pasta temporária da cópia, apagada no fim.
struct TempCopy(PathBuf);

impl Drop for TempCopy {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Linhas guardadas, com teto e sem caracteres de controle (são texto do plugin, mostrado no terminal).
#[derive(Clone, Default)]
struct Lines(Arc<Mutex<Vec<String>>>);

impl Lines {
    fn push(&self, line: String) {
        let mut lines = self.0.lock().unwrap();
        if lines.len() < MAX_LINES {
            lines.push(super::printable(&line));
        }
    }

    fn take(&self) -> Vec<String> {
        std::mem::take(&mut self.0.lock().unwrap())
    }
}

/// Atende o que o plugin pede durante o check: não há daemon, então a ponte recusa.
struct CheckHandler {
    log: Lines,
}

impl CheckHandler {
    fn record(&self, params: &Value) {
        let message = match &params["message"] {
            Value::String(text) => text.clone(),
            other => other.to_string(),
        };
        let level = params["level"].as_str().unwrap_or("info");
        self.log.push(format!("[{}] {}", super::super::logs_safe(level), manifest::clip(&message, 2000)));
    }
}

impl Handler for CheckHandler {
    fn request(&self, method: String, params: Value) -> BoxFuture<'static, Result<Value, RpcError>> {
        match method.as_str() {
            "api" => {
                self.log.push(format!(
                    "[api] {} {} recusado: o check não tem daemon",
                    super::super::logs_safe(params["method"].as_str().unwrap_or("?")),
                    super::super::logs_safe(params["path"].as_str().unwrap_or("?")),
                ));
                Box::pin(async { Err(RpcError::new(rpc::REFUSED, "o check --run não tem daemon: a ponte `api` só existe com o plugin instalado")) })
            }
            "http/request" | "https/get" | "project/read" => {
                let what = ["url", "path"].into_iter().find_map(|key| params[key].as_str()).unwrap_or("?");
                self.log.push(format!("[{method}] {} recusado: o check não tem daemon", super::super::logs_safe(what)));
                Box::pin(async move { Err(RpcError::new(rpc::REFUSED, format!("o check --run não tem daemon: `{method}` só responde com o plugin instalado"))) })
            }
            "log" => {
                self.record(&params);
                Box::pin(async { Ok(Value::Null) })
            }
            other => {
                let message = format!("método desconhecido: {}", super::super::logs_safe(other));
                Box::pin(async move { Err(RpcError::new(rpc::METHOD_NOT_FOUND, message)) })
            }
        }
    }

    fn notification(&self, method: String, params: Value) {
        match method.as_str() {
            "log" => self.record(&params),
            other => self.log.push(format!("[aviso] notificação desconhecida: {}", super::super::logs_safe(other))),
        }
    }
}

/// Abre a pasta de plugin `dir` no sandbox e conversa com ela. Erro só quando nem dá para começar (pasta
/// inválida, cópia que falha); o resto vai para os passos do relatório.
pub async fn check_run(dir: &Path) -> Result<CheckReport, String> {
    let mut report = CheckReport { steps: Vec::new(), stderr: Vec::new(), log: Vec::new() };
    let validation = super::validate(dir);
    if !validation.ok() {
        return Err("a pasta não passa no validate (rode `av plugin validate`)".into());
    }
    let started = Instant::now();
    match tokio::task::spawn_blocking(sandbox::detect).await {
        Ok(Availability::Ready { tool, version }) => {
            report.step("sandbox", true, format!("{} ({version})", tool.display()), started);
        }
        Ok(Availability::Unavailable { reason, .. }) => {
            report.step("sandbox", false, format!("sandbox indisponível: {reason}"), started);
            return Ok(report);
        }
        Err(e) => return Err(format!("não deu para conferir o sandbox: {e}")),
    }
    let source = validation.dir.clone();
    let id = validation.manifest.as_ref().map(|m| m.id.clone()).unwrap_or_default();
    let (copy, plugin_dir) = tokio::task::spawn_blocking(move || prepare(&source, &id))
        .await
        .map_err(|e| e.to_string())??;
    let result = talk(&plugin_dir, &mut report).await;
    drop(copy);
    result.map(|()| report)
}

/// Copia a pasta para `<tmp>/av-plugin-check-*/<id>`, com `data/` (0700) dentro.
fn prepare(source: &Path, id: &str) -> Result<(TempCopy, PathBuf), String> {
    let root = std::env::temp_dir().join(format!("av-plugin-check-{}", uuid::Uuid::new_v4().simple()));
    // Só do usuário: a pasta temporária do sistema é de todos, e a cópia tem o código do plugin. `create`
    // falha se o nome já existir (ninguém prepara a pasta antes).
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut builder = std::fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(&root).map_err(|e| format!("não deu para criar {}: {e}", root.display()))?;
    let copy = TempCopy(root.canonicalize().map_err(|e| e.to_string())?);
    let plugin_dir = copy.0.join(id);
    copy_tree(source, &plugin_dir)?;
    builder.create(plugin_dir.join("data")).map_err(|e| format!("não deu para criar a pasta data: {e}"))?;
    Ok((copy, plugin_dir))
}

async fn talk(plugin_dir: &Path, report: &mut CheckReport) -> Result<(), String> {
    let manifest = manifest::load(plugin_dir, &super::super::is_known_scope).map_err(|e| format!("a cópia não ficou válida: {e}"))?;
    let data_dir = plugin_dir.join("data");
    let mut command = vec![manifest.program.display().to_string()];
    command.extend(manifest.command.iter().skip(1).cloned());
    let spec = SandboxSpec {
        plugin_dir: plugin_dir.to_owned(),
        data_dir: data_dir.clone(),
        command,
        network: manifest.permissions.network,
        env: vec![("AV_PLUGIN_ID".into(), manifest.id.clone()), ("AV_PLUGIN_API".into(), manifest.api.to_string())],
        secret_env: false,
    };
    let started = Instant::now();
    let mut child = match tokio::task::spawn_blocking(move || sandbox::command(&spec)).await.map_err(|e| e.to_string())? {
        Ok(mut command) => match command.spawn() {
            Ok(child) => child,
            Err(e) => {
                report.step("initialize", false, format!("não deu para abrir o processo: {e}"), started);
                return Ok(());
            }
        },
        Err(e) => {
            report.step("initialize", false, format!("{e:#}"), started);
            return Ok(());
        }
    };
    let (Some(stdin), Some(stdout), Some(stderr)) = (child.stdin.take(), child.stdout.take(), child.stderr.take()) else {
        sandbox::stop(&mut child, STOP_GRACE).await;
        return Err("o processo abriu sem os canais padrão".into());
    };
    let errors = Lines::default();
    let collector = {
        let errors = errors.clone();
        tokio::spawn(async move {
            let mut lines = CappedLines::new(stderr, STDERR_LINE);
            while let Ok(Some(line)) = lines.next_line().await {
                match line {
                    Line::Text(text) => errors.push(text),
                    Line::TooLong(n) => errors.push(format!("(linha de {n} bytes descartada)")),
                }
            }
        })
    };
    let log = Lines::default();
    let handler = Arc::new(CheckHandler { log: log.clone() });
    let warnings = log.clone();
    let peer = rpc::start(stdout, stdin, handler, Arc::new(move |line| warnings.push(format!("[protocolo] {line}"))));

    let config: Map<String, Value> =
        manifest.settings_schema.as_ref().map(|schema| schema.effective(&Map::new())).unwrap_or_default();
    let init = json!({
        "api": manifest.api,
        "protocol": crate::plugins::protocol::offer(),
        "plugin": { "id": manifest.id, "version": manifest.version },
        "config": config,
        "data_dir": data_dir,
    });
    let started = Instant::now();
    let initialized = match peer.request("initialize", init, INIT).await {
        Ok(ref reply) if crate::plugins::protocol::negotiate(reply).is_err() => {
            report.step("initialize", false, crate::plugins::protocol::negotiate(reply).unwrap_err(), started);
            false
        }
        Ok(Value::Object(result)) => {
            let name = result.get("name").and_then(Value::as_str).map(|n| format!(" ({})", manifest::clip(n, 80))).unwrap_or_default();
            report.step("initialize", true, format!("respondeu{name}"), started);
            true
        }
        Ok(_) => {
            report.step("initialize", false, "a resposta não é um objeto (o daemon deixaria o plugin `crashed`)", started);
            false
        }
        Err(e) => {
            report.step("initialize", false, exited(&mut child, e.message).await, started);
            false
        }
    };
    if initialized && manifest.contributes.tools {
        let started = Instant::now();
        match peer.request("tools/list", json!({}), TOOLS).await {
            Ok(listed) => {
                let (ok, detail) = tools_detail(&manifest.id, &listed);
                report.step("tools/list", ok, detail, started);
            }
            Err(e) => report.step("tools/list", false, exited(&mut child, e.message).await, started),
        }
    }
    if initialized && !peer.is_closed() {
        let started = Instant::now();
        let answered = peer.request("shutdown", Value::Null, SHUTDOWN).await;
        let gone = tokio::time::timeout(SHUTDOWN, child.wait()).await.is_ok();
        let (ok, detail) = match (answered, gone) {
            (_, true) => (true, "saiu sozinho".to_owned()),
            (Ok(_), false) => (false, format!("respondeu, mas não saiu em {} s (o daemon encerra à força)", SHUTDOWN.as_secs())),
            (Err(e), false) => (false, format!("{} e não saiu (o daemon encerra à força)", e.message)),
        };
        report.step("shutdown", ok, detail, started);
    }
    peer.close("fim do check");
    sandbox::stop(&mut child, STOP_GRACE).await;
    let _ = tokio::time::timeout(Duration::from_secs(1), collector).await;
    report.stderr = errors.take();
    report.log = log.take();
    Ok(())
}

/// O motivo de um pedido que falhou, com o código de saída se o processo já saiu.
async fn exited(child: &mut tokio::process::Child, reason: String) -> String {
    match tokio::time::timeout(Duration::from_millis(500), child.wait()).await {
        Ok(Ok(status)) => format!("{reason} (o processo saiu: {status})"),
        _ => reason,
    }
}

/// Confere a resposta do `tools/list` como o daemon a trataria (nome final `<id>__<nome>`).
fn tools_detail(id: &str, listed: &Value) -> (bool, String) {
    let Some(tools) = listed.get("tools").and_then(Value::as_array) else {
        return (false, "a resposta não tem `tools` em lista".into());
    };
    let mut names = Vec::new();
    let mut problems = Vec::new();
    for (i, tool) in tools.iter().enumerate() {
        let Some(name) = tool.get("name").and_then(Value::as_str) else {
            problems.push(format!("ferramenta {i} sem `name`"));
            continue;
        };
        let full = format!("{id}__{name}");
        if !crate::tool_sources::valid_tool_name(&full) {
            problems.push(format!("{}: o nome final {} foge de [A-Za-z0-9_-]{{1,64}}", manifest::clip(name, 64), manifest::clip(&full, 80)));
        }
        if tool.get("inputSchema").is_some_and(|s| !s.is_object()) {
            problems.push(format!("{}: `inputSchema` não é um objeto", manifest::clip(name, 64)));
        }
        names.push(manifest::clip(name, 64));
    }
    let max = crate::tool_sources::MAX_TOOLS_PER_SOURCE;
    if tools.len() > max {
        problems.push(format!("{} ferramentas: o daemon aceita até {max}", tools.len()));
    }
    if problems.is_empty() {
        (true, format!("{} ferramenta(s): {}", names.len(), names.join(", ")))
    } else {
        (false, problems.join("; "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn pedido_que_precisa_do_daemon_e_recusado_e_aparece_no_relatorio() {
        let handler = CheckHandler { log: Lines::default() };
        for (method, params) in [("http/request", json!({ "url": "https://a.com/x" })), ("project/read", json!({ "project_id": "p", "path": "a.md" }))] {
            assert_eq!(handler.request(method.into(), params).await.unwrap_err().code, rpc::REFUSED, "{method}");
        }
        assert_eq!(handler.request("inventado".into(), Value::Null).await.unwrap_err().code, rpc::METHOD_NOT_FOUND);
        let log = handler.log.take();
        assert!(log[0].contains("https://a.com/x") && log[1].contains("a.md") && log.len() == 2, "{log:?}");
    }

    #[test]
    fn ferramentas_conferidas_como_o_daemon() {
        let (ok, detail) = tools_detail("ex", &json!({ "tools": [{ "name": "eco", "inputSchema": { "type": "object" } }, { "name": "b" }] }));
        assert!(ok, "{detail}");
        assert_eq!(detail, "2 ferramenta(s): eco, b");
        let (ok, detail) = tools_detail("ex", &json!({ "tools": [{ "name": "com espaço" }, { "description": "x" }, { "name": "c", "inputSchema": 3 }] }));
        assert!(!ok);
        assert!(detail.contains("com espaço") && detail.contains("sem `name`") && detail.contains("inputSchema"), "{detail}");
        assert!(!tools_detail("ex", &json!({})).0);
        let many = |n: usize| json!({ "tools": (0..n).map(|i| json!({ "name": format!("t{i}") })).collect::<Vec<_>>() });
        assert!(tools_detail("ex", &many(crate::tool_sources::MAX_TOOLS_PER_SOURCE)).0, "o que o daemon aceita passa");
        assert!(!tools_detail("ex", &many(crate::tool_sources::MAX_TOOLS_PER_SOURCE + 1)).0);
    }
}
