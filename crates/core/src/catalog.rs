use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{ChildStdin, Command};

use crate::{AgentKind, ModelInfo, ModelPrice};

/// `env`: a conta de quem é o catálogo (`Adapter::account_env`); cada plano pode ter os seus modelos.
pub(crate) async fn models(kind: AgentKind, program: &Path, env: &[(&'static str, Option<PathBuf>)]) -> Result<Vec<ModelInfo>> {
    let new_command = || {
        let mut command: Command = crate::process::agent_command(program).into();
        for (name, value) in env {
            match value {
                Some(value) => command.env(name, value),
                None => command.env_remove(name),
            };
        }
        // Como toda CLI de agent (AGENTS.md): com `TASK_ENV` (sem ele, ela alcança o MCP do terminal) e aberta por
        // `process::spawn_agent`, dentro da árvore (no Windows, o Job Object; `kill_on_drop` só alcança o filho direto).
        command.kill_on_drop(true).stderr(Stdio::null()).env(crate::adapters::TASK_ENV, "1");
        command
    };
    let mut command = new_command();
    tokio::time::timeout(Duration::from_secs(8) + EFFORT_TIMEOUT, async {
        match kind {
            AgentKind::ClaudeCode => claude_models(command).await,
            AgentKind::Codex => codex_models(command).await,
            AgentKind::Omp => {
                command.args(["models", "--json", "--no-extensions"]);
                let mut config = new_command();
                config.args(["config", "list", "--json"]);
                // Sem a configuração, a lista sai igual, só sem o modelo e o esforço padrão.
                let (payload, config) = tokio::join!(omp_json(command), tokio::time::timeout(EFFORT_TIMEOUT, omp_json(config)));
                let mut models = omp_catalog(&payload?)?;
                if let Ok(Ok(config)) = config {
                    omp_config_defaults(&mut models, &config);
                }
                Ok(models)
            }
            AgentKind::Agy => {
                command.arg("models").stdin(Stdio::null()).stdout(Stdio::piped());
                let mut child = crate::process::spawn_agent(&mut command)?;
                let mut stdout = Vec::new();
                tokio::io::AsyncReadExt::read_to_end(&mut child.stdout.take().context("stdout")?, &mut stdout).await?;
                let status = child.wait().await?;
                ensure!(status.success(), "Antigravity saiu com {status}");
                Ok(agy_catalog(&String::from_utf8_lossy(&stdout), crate::adapters::agy::default_model().as_deref()))
            }
        }
    })
    .await
    .context("tempo limite ao listar modelos")?
}

/// Quanto a busca do esforço padrão pode somar à consulta: passado isso, a lista sai sem o que faltou.
const EFFORT_TIMEOUT: Duration = Duration::from_secs(4);

async fn omp_json(mut command: Command) -> Result<Value> {
    command.stdin(Stdio::null()).stdout(Stdio::piped());
    let mut child = crate::process::spawn_agent(&mut command)?;
    let mut stdout = Vec::new();
    tokio::io::AsyncReadExt::read_to_end(&mut child.stdout.take().context("stdout")?, &mut stdout).await?;
    let status = child.wait().await?;
    ensure!(status.success(), "Oh My Pi saiu com {status}");
    Ok(serde_json::from_slice(&stdout)?)
}

async fn claude_models(mut command: Command) -> Result<Vec<ModelInfo>> {
    command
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
        .stdout(Stdio::piped());
    let mut child = crate::process::spawn_agent(&mut command)?;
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
    let listed = &response["response"]["models"];
    let mut models = claude_catalog(listed)?;
    // Uma CLI sem o `get_settings`, ou que demora, só deixa o padrão desconhecido.
    let _ = tokio::time::timeout(EFFORT_TIMEOUT, claude_default_efforts(&mut input, &mut lines, listed, &mut models)).await;
    Ok(models)
}

/// O esforço com que cada modelo roda sem `--effort`, perguntado à própria CLI: o `get_settings` conta o que vale depois da
/// variável `CLAUDE_CODE_EFFORT_LEVEL`, do `settings.json` da conta e do padrão do modelo. Ler só o arquivo erraria: o
/// `effortLevel` geral não vale em todo modelo (conferido com a 2.1.358). O modelo muda por `apply_flag_settings`, que é só
/// desta sessão e responde na hora: o `set_model` confere na rede cada id completo, perto de 1 s por modelo.
async fn claude_default_efforts<R: tokio::io::AsyncBufRead + Unpin>(
    input: &mut ChildStdin,
    lines: &mut tokio::io::Lines<R>,
    listed: &Value,
    models: &mut [ModelInfo],
) -> Result<()> {
    for model in models.iter_mut().filter(|m| !m.efforts.is_empty()) {
        let mut answers = Vec::new();
        for (ask, request) in [
            ("model", json!({ "subtype": "apply_flag_settings", "settings": { "model": model.id } })),
            ("settings", json!({ "subtype": "get_settings" })),
        ] {
            let id = format!("{ask}:{}", model.id);
            send(input, json!({ "type": "control_request", "request_id": id, "request": request })).await?;
            let reply = receive(lines, |msg| msg["type"] == "control_response" && msg["response"]["request_id"] == id.as_str()).await?;
            answers.push(reply["response"].clone());
        }
        let resolved = entries(listed)?.iter().find(|m| m["value"] == model.id.as_str()).and_then(|m| text(&m["resolvedModel"]));
        if answers.iter().all(|a| a["subtype"] == "success") {
            model.default_effort = claude_applied_effort(&answers[1]["response"]["applied"], resolved.as_deref());
        }
    }
    Ok(())
}

/// O esforço em vigor na resposta do `get_settings`, se ela fala do modelo pedido.
fn claude_applied_effort(applied: &Value, model: Option<&str>) -> Option<String> {
    let base = |id: &str| id.split('[').next().unwrap_or(id).to_owned();
    (applied["model"].as_str().map(base)? == base(model?)).then(|| text(&applied["effort"]))?.filter(|e| crate::model::valid_effort(e))
}

async fn codex_models(mut command: Command) -> Result<Vec<ModelInfo>> {
    command.args(["app-server", "--listen", "stdio://"]).stdin(Stdio::piped()).stdout(Stdio::piped());
    let mut child = crate::process::spawn_agent(&mut command)?;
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

    // O padrão do `model/list` é o da OpenAI; o que o Codex roda sem `-m` vem da config do usuário.
    send(&mut input, json!({"id": 1, "method": "config/read", "params": {}})).await?;
    let config = receive(&mut lines, |msg| msg["id"] == 1).await?;

    let mut models = Vec::new();
    let mut cursor = Value::Null;
    let mut id = 2;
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
            None => break,
        }
        id += 1;
    }
    codex_config_defaults(&mut models, &config["result"]["config"]);
    Ok(models)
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
                blocked: false,
                name: text(&m["displayName"]).unwrap_or_else(|| id.clone()),
                description: text(&m["description"]),
                provider: None,
                default: is_default,
                efforts: strings(&m["supportedEffortLevels"]),
                default_effort: None,
                effort_without_model: None,
                price: None,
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
                blocked: false,
                name: text(&m["displayName"]).unwrap_or_else(|| id.clone()),
                description: text(&m["description"]),
                provider: None,
                default: m["isDefault"] == true,
                efforts: m["supportedReasoningEfforts"]
                    .as_array()
                    .map(|l| l.iter().filter_map(|e| text(&e["reasoningEffort"])).collect())
                    .unwrap_or_default(),
                default_effort: text(&m["defaultReasoningEffort"]),
                effort_without_model: None,
                price: None,
                id,
            })
        })
        .collect()
}

/// O `model` e o `model_reasoning_effort` da config do Codex (`config/read`) valem sobre o padrão do catálogo:
/// é com eles que a CLI roda quando a tarefa não escolhe. Modelo da config fora do catálogo entra com o id.
fn codex_config_defaults(models: &mut Vec<ModelInfo>, config: &Value) {
    if let Some(model) = text(&config["model"]) {
        if !models.iter().any(|m| m.id == model) {
            models.insert(0, ModelInfo {
                blocked: false,
                name: model.clone(),
                description: None,
                provider: None,
                default: false,
                efforts: Vec::new(),
                default_effort: None,
                effort_without_model: None,
                price: None,
                id: model.clone(),
            });
        }
        for m in models.iter_mut() {
            m.default = m.id == model;
        }
    }
    // Vale também no modelo que não lista o nível: o `thread/start` responde com ele (conferido com a 0.179).
    if let Some(effort) = text(&config["model_reasoning_effort"]) {
        for m in models.iter_mut() {
            m.default_effort = Some(effort.clone());
        }
    }
}

/// Oh My Pi: `selector` é `provedor/modelo`; o mesmo modelo pode vir de vários provedores.
fn omp_catalog(payload: &Value) -> Result<Vec<ModelInfo>> {
    entries(&payload["models"])?
        .iter()
        .map(|m| {
            let id = required(m, "selector")?;
            Ok(ModelInfo {
                blocked: false,
                name: text(&m["name"]).unwrap_or_else(|| id.clone()),
                description: None,
                provider: text(&m["provider"]),
                default: false,
                efforts: strings(&m["thinking"]),
                default_effort: None,
                effort_without_model: None,
                price: omp_price(&m["cost"]),
                id,
            })
        })
        .collect()
}

/// O modelo e o esforço padrão da configuração do Oh My Pi (`config list --json`, que já junta os arquivos e os padrões da
/// CLI). Sem modelo escolhido vale o papel `default` (`provedor/modelo:esforço`); com `--model`, ou sem esforço no papel, o
/// `defaultThinkingLevel`. O nível que o modelo não aceita a CLI troca por outro, sem dizer qual aqui: fica desconhecido
/// (conferido com a 19.9.1).
fn omp_config_defaults(models: &mut [ModelInfo], config: &Value) {
    let accepts = |m: &ModelInfo, level: &str| !m.efforts.is_empty() && (level == "auto" || m.efforts.iter().any(|e| e == level));
    if let Some(level) = text(&config["defaultThinkingLevel"]["value"]) {
        for m in models.iter_mut().filter(|m| accepts(m, &level)) {
            m.default_effort = Some(level.clone());
        }
    }
    let Some(role) = text(&config["modelRoles"]["value"]["default"]) else { return };
    let (at, level) = match models.iter().position(|m| m.id == role) {
        Some(at) => (at, None),
        None => {
            let Some((id, level)) = role.rsplit_once(':') else { return };
            let Some(at) = models.iter().position(|m| m.id == id) else { return };
            (at, Some(level))
        }
    };
    let model = &mut models[at];
    model.default = true;
    if let Some(level) = level {
        let known = level == "off" || accepts(model, level);
        set_unchosen_effort(model, known.then(|| level.to_owned()));
    }
}

/// O esforço do modelo padrão quando nem o modelo é escolhido. Desconhecido, o do modelo também deixa de valer: a tela não
/// saberia distinguir um do outro.
fn set_unchosen_effort(model: &mut ModelInfo, effort: Option<String>) {
    match effort {
        None => model.default_effort = None,
        effort if effort == model.default_effort => {}
        effort => model.effort_without_model = effort,
    }
}

/// `cost` de um modelo do Oh My Pi (dólares por milhão de tokens). Zerado: sem preço conhecido.
fn omp_price(cost: &Value) -> Option<ModelPrice> {
    let price = ModelPrice {
        input: cost["input"].as_f64()?,
        output: cost["output"].as_f64()?,
        cached: cost["cacheRead"].as_f64().filter(|c| *c > 0.0),
        cache_write: cost["cacheWrite"].as_f64().filter(|c| *c > 0.0),
    };
    (price.input > 0.0 || price.output > 0.0).then_some(price)
}

/// Provedores do Oh My Pi que vendem os modelos do Codex, do preferido ao último.
const CODEX_PROVIDERS: [&str; 2] = ["openai-codex", "openai"];

/// Preço de um modelo do Codex no catálogo do Oh My Pi.
pub fn codex_price_in(omp_models: &[ModelInfo], model: &str) -> Option<ModelPrice> {
    CODEX_PROVIDERS.iter().find_map(|provider| {
        omp_models
            .iter()
            .find(|m| m.provider.as_deref() == Some(*provider) && m.id == format!("{provider}/{model}"))
            .and_then(|m| m.price)
    })
}

/// Antigravity: `agy models` lista um modelo por linha, `id<TAB>nome` (1.5.30), depois de um aviso
/// (`Fetching available models...`) sem tab. Ela lista uma variante por esforço (`gemini-4-neon-high`, "Gemini Neon
/// (High)"): aqui elas viram um modelo só, a família, com os esforços dele, como nas outras CLIs. `default`: o modelo da
/// configuração do usuário, pelo id ou pelo nome; sem ele, a CLI usa o primeiro da lista (conferido com a 1.6.5).
///
/// O esforço padrão sai das mesmas regras, que a ponte do hub também segue (`pick_model`, em `crates/cli/src/agy_hub`): sem
/// modelo escolhido, o da variante da configuração ou da primeira da lista; com a família em `--model`, o da primeira da lista,
/// se for dela, ou o `medium`. Quando a configuração aponta outra variante da mesma família, não se sabe qual das duas vence
/// com `--model`: fica desconhecido. Família sem `medium` também.
fn agy_catalog(text: &str, default: Option<&str>) -> Vec<ModelInfo> {
    use crate::adapters::agy::{EFFORTS, model_slug, split_variant};
    let wanted = default.map(model_slug);
    let mut models: Vec<ModelInfo> = Vec::new();
    // A primeira variante da lista e a da configuração: a família e o esforço.
    type Variant = (String, Option<String>);
    let (mut main, mut chosen): (Option<Variant>, Option<Variant>) = (None, None);
    for line in text.lines() {
        let Some((id, name)) = line.split_once('\t') else { continue };
        let (id, name) = (id.trim(), name.trim());
        if id.is_empty() || id.contains(' ') {
            continue;
        }
        let name = if name.is_empty() { id } else { name };
        // Só é variante com o esforço também no nome: um `-max` pode ser parte do nome de um modelo.
        let variant = split_variant(id).and_then(|(family, effort)| {
            let (base, label) = name.strip_suffix(')')?.rsplit_once(" (")?;
            label.eq_ignore_ascii_case(effort).then_some((family, base, effort))
        });
        let (family, base, effort) = variant.map_or((id, name, None), |(family, base, effort)| (family, base, Some(effort)));
        let at = models.iter().position(|m| m.id == family).unwrap_or_else(|| {
            models.push(ModelInfo {
                blocked: false,
                id: family.to_owned(),
                name: base.to_owned(),
                description: None,
                provider: None,
                default: false,
                efforts: Vec::new(),
                default_effort: None,
                effort_without_model: None,
                price: None,
            });
            models.len() - 1
        });
        let model = &mut models[at];
        model.efforts.extend(effort.map(str::to_owned));
        model.default |= default == Some(name) || wanted.as_deref().is_some_and(|w| w == id || w == family);
        let this = || (family.to_owned(), effort.map(str::to_owned));
        main.get_or_insert_with(this);
        if default == Some(name) || wanted.as_deref() == Some(id) {
            chosen = Some(this());
        }
    }
    for model in &mut models {
        model.efforts.sort_by_key(|e| EFFORTS.iter().position(|x| x == e));
        let of_main = main.as_ref().filter(|(family, _)| *family == model.id).and_then(|(_, effort)| effort.clone());
        model.default_effort = of_main.or_else(|| model.efforts.iter().find(|e| *e == "medium").cloned());
        if let Some((_, effort)) = chosen.as_ref().filter(|(family, effort)| *family == model.id && *effort != model.default_effort) {
            model.default_effort = None;
            model.effort_without_model.clone_from(effort);
        }
    }
    if !models.iter().any(|m| m.default) && let Some(first) = models.first_mut() {
        first.default = true;
    }
    models
}

/// Preço de um modelo do Antigravity, que atende o Gemini e o Claude com o esforço no fim do id
/// (`gemini-4-neon-high`, `claude-opus-5-5-low`): o Claude pela tabela da Anthropic e o Gemini pelo provedor `google`
/// do catálogo do Oh My Pi, com o id inteiro ou sem o esforço.
pub fn agy_price_in(omp_models: &[ModelInfo], model: &str) -> Option<ModelPrice> {
    let base = crate::adapters::agy::split_variant(model).map_or(model, |(family, _)| family);
    if base.starts_with("claude-") {
        return claude_price_in(omp_models, base).or_else(|| builtin_anthropic_price(base));
    }
    [model, base].iter().find_map(|m| {
        let id = format!("google/{m}");
        omp_models.iter().find(|x| x.provider.as_deref() == Some("google") && x.id == id).and_then(|x| x.price)
    })
}

/// Preço de um modelo do Claude no catálogo do Oh My Pi.
pub fn claude_price_in(omp_models: &[ModelInfo], model: &str) -> Option<ModelPrice> {
    let id = format!("anthropic/{model}");
    omp_models.iter().find(|m| m.provider.as_deref() == Some("anthropic") && m.id == id).and_then(|m| m.price)
}

/// Preços da página de preços da Anthropic (platform.claude.com/docs/en/about-claude/pricing) em
/// 28/11/2026, para quando o Oh My Pi não lista o provedor `anthropic` (sem ele instalado ou com o login
/// da Anthropic expirado, o `omp models` só traz provedores com credencial). Entrada, entrada lida do
/// cache, gravação no cache por 5 minutos e saída por milhão de tokens. O Haiku 5.5 usa o preço de
/// prompts até 100 mil tokens. O Opus 5.6 e o Sonnet 5.6 são de 10/12/2026.
const ANTHROPIC_PRICES: &[(&str, f64, f64, f64, f64)] = &[
    ("claude-fable-5-2", 8.00, 0.20, 10.00, 40.00),
    ("claude-mythos-5-2", 8.00, 0.20, 10.00, 40.00),
    ("claude-fable-5-1", 10.00, 0.25, 12.50, 50.00),
    ("claude-mythos-5-1", 10.00, 0.25, 12.50, 50.00),
    ("claude-fable-5", 10.00, 1.00, 12.50, 50.00),
    ("claude-mythos-5", 10.00, 1.00, 12.50, 50.00),
    ("claude-opus-5-6", 4.00, 0.20, 5.00, 20.00),
    ("claude-opus-5-5", 4.00, 0.20, 5.00, 20.00),
    ("claude-opus-5", 5.00, 0.50, 6.25, 25.00),
    ("claude-opus-4-8", 5.00, 0.50, 6.25, 25.00),
    ("claude-opus-4-7", 5.00, 0.50, 6.25, 25.00),
    ("claude-opus-4-6", 5.00, 0.50, 6.25, 25.00),
    ("claude-opus-4-5", 5.00, 0.50, 6.25, 25.00),
    ("claude-opus-4-1", 15.00, 1.50, 18.75, 75.00),
    ("claude-opus-4", 15.00, 1.50, 18.75, 75.00),
    ("claude-sonnet-5-6", 2.00, 0.10, 2.50, 10.00),
    ("claude-sonnet-5-5", 2.00, 0.10, 2.50, 10.00),
    ("claude-sonnet-5", 2.00, 0.20, 2.50, 10.00),
    ("claude-sonnet-4-6", 3.00, 0.30, 3.75, 15.00),
    ("claude-sonnet-4-5", 3.00, 0.30, 3.75, 15.00),
    ("claude-sonnet-4", 3.00, 0.30, 3.75, 15.00),
    ("claude-haiku-5-5", 0.10, 0.01, 0.125, 0.50),
    ("claude-haiku-4-5", 1.00, 0.10, 1.25, 5.00),
];

/// Preço embutido de um modelo do Claude. Aceita o id com data (`claude-haiku-4-5-20251001`), o sufixo de contexto longo
/// (`claude-opus-5-5[1m]`) e os ids do Bedrock e do Vertex, que têm o mesmo preço de lista.
pub fn builtin_anthropic_price(model: &str) -> Option<ModelPrice> {
    let base = crate::benchmarks::strip_model_decorations(model);
    ANTHROPIC_PRICES
        .iter()
        .find(|(id, ..)| *id == base)
        .map(|&(_, input, cached, cache_write, output)| ModelPrice { input, output, cached: Some(cached), cache_write: Some(cache_write) })
}

/// Preços Standard (contexto até 272 mil tokens) da página de preços da OpenAI em 24/11/2026,
/// para quem não tem o Oh My Pi. Entrada, entrada em cache e saída por milhão de tokens.
const OPENAI_PRICES: &[(&str, f64, f64, f64)] = &[
    ("gpt-6.2-sol", 2.00, 0.10, 10.00),
    ("gpt-6.2-astra", 8.00, 0.40, 40.00),
    ("gpt-6.1-terra", 1.00, 0.05, 5.00),
    ("gpt-6.1-sol", 2.00, 0.10, 10.00),
    ("gpt-6-astra", 10.00, 1.00, 50.00),
    ("gpt-6-sol", 2.00, 0.20, 10.00),
    ("gpt-6-luna", 0.10, 0.01, 0.50),
    ("gpt-5.6-sol", 4.00, 0.40, 20.00),
    ("gpt-5.6-terra", 2.00, 0.20, 12.00),
    ("gpt-5.6-luna", 0.20, 0.02, 1.20),
    ("gpt-5.3-codex", 1.75, 0.175, 14.00),
];

/// Preço embutido de um modelo da OpenAI.
pub fn builtin_openai_price(model: &str) -> Option<ModelPrice> {
    OPENAI_PRICES
        .iter()
        .find(|(id, ..)| *id == model)
        .map(|&(_, input, cached, output)| ModelPrice { input, output, cached: Some(cached), cache_write: None })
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
    fn preco_do_codex_vem_do_catalogo_do_omp_ou_da_tabela_embutida() {
        let models = omp_catalog(&json!({"models": [
            {"selector": "openai/gpt-6.2-sol", "provider": "openai", "cost": {"input": 3, "output": 12, "cacheRead": 0.3}},
            {"selector": "openai-codex/gpt-6.2-sol", "provider": "openai-codex", "cost": {"input": 2, "output": 10, "cacheRead": 0.1, "cacheWrite": 0}},
            {"selector": "openai-codex/gpt-reserve", "provider": "openai-codex", "cost": {"input": 0, "output": 0}},
        ]}))
        .unwrap();
        assert_eq!(codex_price_in(&models, "gpt-6.2-sol"), Some(ModelPrice { input: 2.0, output: 10.0, cached: Some(0.1), cache_write: None }));
        assert_eq!(codex_price_in(&models, "gpt-reserve"), None);
        assert_eq!(builtin_openai_price("gpt-6-luna"), Some(ModelPrice { input: 0.1, output: 0.5, cached: Some(0.01), cache_write: None }));
        assert_eq!(builtin_openai_price("codex-auto-review"), None);
        // 1 M de entrada (800 mil do cache) e 100 mil de saída: 0,4 + 0,08 + 1,0.
        let tokens = crate::model::TokenUsage { input: 1_000_000, output: 100_000, cached: 800_000, cache_write: 0 };
        assert!((ModelPrice { input: 2.0, output: 10.0, cached: Some(0.1), cache_write: None }.cost(&tokens) - 1.48).abs() < 1e-9);
        // Claude: 100 mil gravados no cache a 6,25 e 900 mil lidos a 0,5; nada de entrada comum.
        let claude = crate::model::TokenUsage { input: 1_000_000, output: 0, cached: 900_000, cache_write: 100_000 };
        let price = ModelPrice { input: 5.0, output: 25.0, cached: Some(0.5), cache_write: Some(6.25) };
        assert!((price.cost(&claude) - (0.625 + 0.45)).abs() < 1e-9);
    }

    #[test]
    fn preco_embutido_do_claude_aceita_data_e_contexto_longo() {
        let opus = ModelPrice { input: 4.0, output: 20.0, cached: Some(0.2), cache_write: Some(5.0) };
        assert_eq!(builtin_anthropic_price("claude-opus-5-5"), Some(opus));
        assert_eq!(builtin_anthropic_price("claude-opus-5-5[1m]"), Some(opus));
        assert_eq!(builtin_anthropic_price("claude-opus-5-6"), Some(opus));
        assert_eq!(builtin_anthropic_price("claude-sonnet-5-6"), builtin_anthropic_price("claude-sonnet-5-5"));
        assert_eq!(builtin_anthropic_price("claude-haiku-4-5-20251001").map(|p| p.input), Some(1.0));
        assert_eq!(builtin_anthropic_price("eu.anthropic.claude-haiku-4-5-20251001-v1:0").map(|p| p.input), Some(1.0));
        assert_eq!(builtin_anthropic_price("claude-haiku-4-5@20251001").map(|p| p.input), Some(1.0));
        // `claude-opus-4` não pode casar com `claude-opus-4-8` nem o contrário.
        assert_eq!(builtin_anthropic_price("claude-opus-4").map(|p| p.input), Some(15.0));
        assert_eq!(builtin_anthropic_price("claude-opus-4-8").map(|p| p.input), Some(5.0));
        assert_eq!(builtin_anthropic_price("claude-desconhecido"), None);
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
    fn codex_segue_o_modelo_e_o_esforco_da_config() {
        let catalog = json!([
            {"model": "gpt-6.2-sol", "isDefault": true,
             "supportedReasoningEfforts": [{"reasoningEffort": "low"}, {"reasoningEffort": "high"}],
             "defaultReasoningEffort": "low"},
            {"model": "gpt-6.2-astra",
             "supportedReasoningEfforts": [{"reasoningEffort": "medium"}, {"reasoningEffort": "high"}],
             "defaultReasoningEffort": "high"},
        ]);
        let mut models = codex_catalog(&catalog).unwrap();
        codex_config_defaults(&mut models, &json!({"model": "gpt-6.2-astra", "model_reasoning_effort": "medium"}));
        let defaults: Vec<_> = models.iter().map(|m| (m.id.as_str(), m.default, m.default_effort.as_deref())).collect();
        // O esforço da config vale em todos, como o Codex responde, também no que não o lista.
        assert_eq!(defaults, [("gpt-6.2-sol", false, Some("medium")), ("gpt-6.2-astra", true, Some("medium"))]);

        // Sem config, fica o padrão do catálogo; modelo da config fora dele entra no topo.
        let mut models = codex_catalog(&catalog).unwrap();
        codex_config_defaults(&mut models, &Value::Null);
        assert!(models[0].default);
        codex_config_defaults(&mut models, &json!({"model": "meu-modelo"}));
        let defaults: Vec<_> = models.iter().map(|m| (m.id.as_str(), m.default)).collect();
        assert_eq!(defaults, [("meu-modelo", true), ("gpt-6.2-sol", false), ("gpt-6.2-astra", false)]);
    }

    #[test]
    fn antigravity_junta_as_variantes_num_modelo_com_os_esforcos_e_acha_o_preco() {
        // Trecho do `agy models` da 1.6.5, com um modelo sem esforço e um nome que só parece variante.
        let text = "Fetching available models...\ngemini-4-neon-high\tGemini Neon (High)\ngemini-4-neon-xhigh\tGemini Neon (XHigh)\n\
            gemini-4-neon-low\tGemini Neon (Low)\ngemini-pro-orchestrator\tOrchestrator (Carbon)\nfoo-max\tFoo Max\n\
            claude-opus-5-5-low\tClaude Opus 5.5 (Low)\nclaude-opus-5-5-medium\tClaude Opus 5.5 (Medium)\n\n";
        let models = agy_catalog(text, None);
        assert_eq!(models.iter().map(|m| (m.id.as_str(), m.name.as_str(), m.efforts.join(" "))).collect::<Vec<_>>(), [
            ("gemini-4-neon", "Gemini Neon", "low high xhigh".to_owned()),
            ("gemini-pro-orchestrator", "Orchestrator (Carbon)", String::new()),
            ("foo-max", "Foo Max", String::new()),
            ("claude-opus-5-5", "Claude Opus 5.5", "low medium".to_owned()),
        ]);
        // O padrão: o da configuração (o nome antigo, o da lista ou o id) ou, sem ele, o primeiro.
        let default = |wanted| agy_catalog(text, wanted).into_iter().filter(|m| m.default).map(|m| m.id).collect::<Vec<_>>();
        assert_eq!(default(None), ["gemini-4-neon"]);
        assert_eq!(default(Some("Gemini 4 Neon (Low)")), ["gemini-4-neon"]);
        assert_eq!(default(Some("Claude Opus 5.5 (Low)")), ["claude-opus-5-5"]);
        assert_eq!(default(Some("Orchestrator (Carbon)")), ["gemini-pro-orchestrator"]);
        // O esforço: o da primeira da lista na família dela e o `medium` nas outras. A variante da configuração só vale sem
        // modelo escolhido, e deixa o da família em dúvida quando os dois diferem.
        let efforts = |wanted| {
            agy_catalog(text, wanted).into_iter().filter(|m| !m.efforts.is_empty())
                .map(|m| (m.id, m.default_effort.unwrap_or_default(), m.effort_without_model.unwrap_or_default())).collect::<Vec<_>>()
        };
        let row = |id: &str, effort: &str, without: &str| (id.to_owned(), effort.to_owned(), without.to_owned());
        assert_eq!(efforts(None), [row("gemini-4-neon", "high", ""), row("claude-opus-5-5", "medium", "")]);
        assert_eq!(efforts(Some("Gemini 4 Neon (High)")), efforts(None));
        assert_eq!(efforts(Some("Gemini 4 Neon (Low)")), [row("gemini-4-neon", "", "low"), row("claude-opus-5-5", "medium", "")]);
        assert_eq!(efforts(Some("Claude Opus 5.5 (Low)"))[1], row("claude-opus-5-5", "", "low"));
        assert_eq!(agy_price_in(&[], "claude-opus-5-5-low"), builtin_anthropic_price("claude-opus-5-5"));
        let price = ModelPrice { input: 1.0, output: 2.0, cached: None, cache_write: None };
        let google = ModelInfo { id: "google/gemini-4-neon".into(), provider: Some("google".into()), price: Some(price), ..models[0].clone() };
        assert_eq!(agy_price_in(&[google], "gemini-4-neon-high"), Some(price));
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
    fn omp_segue_o_modelo_e_o_esforco_da_config() {
        let defaults = |config: Value| {
            let mut models = omp_catalog(&json!({"models": [
                {"selector": "go/a", "thinking": ["low", "high"]},
                {"selector": "go/b:free", "thinking": ["medium"]},
                {"selector": "go/sem-niveis"},
            ]}))
            .unwrap();
            omp_config_defaults(&mut models, &config);
            models.into_iter().map(|m| (m.default, m.default_effort.unwrap_or_default(), m.effort_without_model.unwrap_or_default())).collect::<Vec<_>>()
        };
        let row = |default, effort: &str, without: &str| (default, effort.to_owned(), without.to_owned());
        let config = |role: &str, level: &str| json!({"modelRoles": {"value": {"default": role}}, "defaultThinkingLevel": {"value": level}});
        // O esforço do papel só vale sem `--model`; com ele, o geral. Modelo que não o aceita fica sem padrão conhecido.
        assert_eq!(defaults(config("go/a:low", "high")), [row(true, "high", "low"), row(false, "", ""), row(false, "", "")]);
        assert_eq!(defaults(config("go/a", "high"))[0], row(true, "high", ""));
        assert_eq!(defaults(config("go/a:max", "high"))[0], row(true, "", ""));
        // O `:` também aparece no id, e o automático vale em todo modelo com níveis.
        assert_eq!(defaults(config("go/b:free", "auto")), [row(false, "auto", ""), row(true, "auto", ""), row(false, "", "")]);
        assert!(defaults(Value::Null).iter().all(|d| *d == row(false, "", "")));
    }

    #[test]
    fn claude_so_usa_o_esforco_do_modelo_pedido() {
        let applied = json!({"model": "claude-opus-5-6[1m]", "effort": "medium"});
        assert_eq!(claude_applied_effort(&applied, Some("claude-opus-5-6")).as_deref(), Some("medium"));
        assert_eq!(claude_applied_effort(&applied, Some("claude-haiku-5-5")), None);
        assert_eq!(claude_applied_effort(&applied, None), None);
        assert_eq!(claude_applied_effort(&json!({"model": "claude-opus-5-6", "effort": null}), Some("claude-opus-5-6")), None);
        assert_eq!(claude_applied_effort(&Value::Null, Some("claude-opus-5-6")), None);
    }

    /// Uma CLI falsa que responde como a 2.1.358: o esforço em vigor sai do `esforcos` da pasta da conta (`modelo=nível`).
    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn claude_pergunta_o_esforco_padrao_de_cada_modelo_na_conta() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let program = dir.path().join("claude");
        let script = r#"#!/bin/sh
model=
while read -r line; do
  id=$(printf '%s' "$line" | sed 's/.*"request_id":"\([^"]*\)".*/\1/')
  case "$line" in
    *'"initialize"'*) body='{"models":[{"value":"default","resolvedModel":"m-opus"},{"value":"opus","resolvedModel":"m-opus","supportedEffortLevels":["low","high"]},{"value":"sonnet","resolvedModel":"m-sonnet","supportedEffortLevels":["low","high"]},{"value":"velho","resolvedModel":"m-velho"}]}' ;;
    *'"apply_flag_settings"'*) model=$(printf '%s' "$line" | sed 's/.*"model":"\([^"]*\)".*/\1/'); body='{}' ;;
    *'"get_settings"'*)
      [ -f "$CLAUDE_CONFIG_DIR/antiga" ] && { printf '{"type":"control_response","response":{"subtype":"error","request_id":"%s"}}\n' "$id"; continue; }
      level=$(sed -n "s/^$model=//p" "$CLAUDE_CONFIG_DIR/esforcos")
      body='{"applied":{"model":"m-'$model'","effort":'${level:-null}'}}' ;;
  esac
  printf '{"type":"control_response","response":{"subtype":"success","request_id":"%s","response":%s}}\n' "$id" "$body"
done
"#;
        std::fs::write(&program, script).unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        let account = |name: &str, file: &str, text: &str| {
            let home = dir.path().join(name);
            std::fs::create_dir(&home).unwrap();
            std::fs::write(home.join(file), text).unwrap();
            home
        };
        let homes = [
            account("principal", "esforcos", "opus=\"medium\"\nsonnet=\"high\"\n"),
            account("trabalho", "esforcos", "opus=\"low\"\n"),
            account("cli-antiga", "antiga", ""),
        ];
        let mut found = Vec::new();
        for home in homes {
            let models = models(AgentKind::ClaudeCode, &program, &[("CLAUDE_CONFIG_DIR", Some(home))]).await.unwrap();
            assert_eq!(models.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), ["opus", "sonnet", "velho"]);
            found.push(models.into_iter().map(|m| m.default_effort.unwrap_or_default()).collect::<Vec<_>>());
        }
        assert_eq!(found, [["medium", "high", ""], ["low", "", ""], ["", "", ""]]);
    }

    #[test]
    fn campo_obrigatorio_ausente_e_erro() {
        assert!(codex_catalog(&json!([{"displayName": "sem id"}])).is_err());
    }
}
