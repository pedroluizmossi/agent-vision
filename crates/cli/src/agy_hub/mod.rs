//! `av agy-hub`: a ponte da sessão viva do Antigravity (ADR 0057). O daemon a abre por tarefa; ela sobe um `agy --hub`, o
//! servidor local que o Antigravity IDE também usa, e fala com ele por Connect RPC em `127.0.0.1`. Com o daemon, fala NDJSON
//! pelo stdin e pelo stdout, como as outras CLIs.
//!
//! Regras:
//!
//! - **A saída padrão é só do protocolo.** A do hub nunca é repassada: ele imprime um endereço com um token de acesso.
//! - **O token do hub nasce aqui e vai só pelo ambiente** (`ANTIGRAVITY_SERVER_CSRF_TOKEN`), nunca no argv nem numa linha.
//! - **O hub ignora o `--settings` do só leitura** (conferido com o 1.6.2: o arquivo proibido foi criado). As regras vão em
//!   toda mensagem ([`message`]), com as de `deny` do usuário, e valem também para os subagents. Se um comando ou uma
//!   escrita passar mesmo assim, a ponte encerra o hub na hora.
//! - **O hub fica no mesmo grupo de processos** (no Windows, no mesmo job): encerrar a árvore da ponte leva os dois.
//! - **Nada daqui decide regra de tarefa.** Fila, fim do trabalho e prazos são do `Runner`; o que o hub conta vira linha em
//!   [`translate`].
//!
//! - **Os pedidos fora de um turno** (ADR 0059: `mcp`, `side`, `messages`, `revert_preview`, `revert`, `fork`) correm à parte,
//!   para não segurar a conversa, e respondem numa linha `response` com `data`. A cópia de uma pergunta paralela só lê e é
//!   apagada no fim.
//!
//! - **O comando de barra vai como um item próprio** (`slashCommand`), com o que o hub disse dele em `GetSlashCommands`: num
//!   texto, o `/plan` chega ao modelo sem a instrução (conferido com o 1.6.4). O `/compact`, que o hub não atende por
//!   mensagem, fica fora da lista.
//!
//! Entrada: `user`, `steer`, `interrupt`, `stop_task`, esses pedidos e `control_response` (a resposta a uma pergunta). Saída: as linhas do
//! `stream-json` do `agy` e as `{"event":"hub"}`, que `av_core::adapters::agy` lê.

mod translate;

use std::collections::{HashMap, VecDeque};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Context, bail};
use av_core::adapters::{agy_slug, agy_variant};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
use tokio::sync::mpsc;
use tokio::time::Instant;

use translate::{Act, Sent, Translator};

const TOKEN_ENV: &str = "ANTIGRAVITY_SERVER_CSRF_TOKEN";
const SERVICE: &str = "exa.language_server_pb.LanguageServerService";
/// Prazo do hub para atender o primeiro pedido.
const START_TIMEOUT: Duration = Duration::from_secs(25);
/// Prazo de um pedido ao hub.
const CALL_TIMEOUT: Duration = Duration::from_secs(30);
/// Quanto uma mensagem aceita espera ser lida com a conversa parada.
const UNREAD_GRACE: Duration = if cfg!(test) { Duration::from_millis(400) } else { Duration::from_secs(10) };
/// Quantas vezes seguidas a ponte volta a pedir a conversa de um subagent que parou de chegar, e o intervalo.
const FOLLOW_RETRIES: u32 = 3;
const FOLLOW_DELAY: Duration = if cfg!(test) { Duration::from_millis(20) } else { Duration::from_secs(1) };
/// Prazo da resposta a uma pergunta paralela, e de quanto em quanto a ponte olha se ela chegou.
const SIDE_TIMEOUT: Duration = Duration::from_secs(170);
/// Quanto a saída espera o que ainda falta dizer ao daemon.
const FLUSH_LIMIT: Duration = if cfg!(test) { Duration::from_millis(100) } else { Duration::from_secs(2) };
const SIDE_POLL: Duration = if cfg!(test) { Duration::from_millis(20) } else { Duration::from_millis(400) };
/// Maior mensagem do stream que a ponte aceita.
const MAX_FRAME: usize = 64 << 20;
/// Quanto esperar para o hub começar a retomada de uma conversa carregada ([`drop_resumed`]), e para ela parar.
const RESUME_WINDOW: Duration = Duration::from_millis(500);
const RESUME_STOP: Duration = Duration::from_secs(5);
/// Maior imagem que vai dentro da mensagem; a maior fica só pelo caminho.
const MAX_IMAGE: u64 = 12 << 20;

#[derive(Debug, Clone, clap::Args)]
pub struct Options {
    /// O executável do `agy`.
    #[arg(long)]
    agy: PathBuf,
    /// Continua esta conversa.
    #[arg(long)]
    conversation: Option<String>,
    #[arg(long)]
    model: Option<String>,
    #[arg(long)]
    effort: Option<String>,
    /// Pasta a mais no workspace.
    #[arg(long = "add-dir")]
    dirs: Vec<String>,
    /// Compacta a conversa ao chegar a tantos tokens.
    #[arg(long)]
    compact_at: Option<u64>,
    /// Nega comandos e escrita.
    #[arg(long)]
    read_only: bool,
    /// Há quem responda às perguntas do agent.
    #[arg(long)]
    ask: bool,
}

#[derive(Clone)]
struct Hub {
    http: reqwest::Client,
    base: String,
    token: String,
}

impl Hub {
    fn request(&self, method: &str) -> reqwest::RequestBuilder {
        self.http
            .post(format!("{}/{SERVICE}/{method}", self.base))
            .header("Connect-Protocol-Version", "1")
            .header("x-codeium-csrf-token", &self.token)
    }

    async fn call(&self, method: &str, body: &Value) -> anyhow::Result<Value> {
        let reply = self.request(method).timeout(CALL_TIMEOUT).json(body).send().await.map_err(|e| e.without_url())?;
        let status = reply.status();
        let text = reply.text().await.map_err(|e| e.without_url())?;
        if !status.is_success() {
            let reason = serde_json::from_str::<Value>(&text).ok().and_then(|v| v["message"].as_str().map(str::to_owned));
            bail!("{method}: {}", reason.unwrap_or_else(|| status.to_string()));
        }
        Ok(serde_json::from_str(&text).unwrap_or(Value::Null))
    }

    /// Lê os estados da conversa até ela ou a ponte acabar.
    async fn follow(self, conversation: String, updates: mpsc::UnboundedSender<Update>) {
        let end = self.stream(&conversation, &updates).await.err().map_or_else(|| "o stream acabou".to_owned(), |e| format!("{e:#}"));
        let _ = updates.send(Update::Ended(conversation, end));
    }

    async fn stream(&self, conversation: &str, updates: &mpsc::UnboundedSender<Update>) -> anyhow::Result<()> {
        let body = json!({ "conversationId": conversation, "subscriberId": "agent-vision" }).to_string();
        let mut framed = vec![0u8];
        framed.extend(u32::try_from(body.len())?.to_be_bytes());
        framed.extend(body.as_bytes());
        let mut reply = self.request("StreamAgentStateUpdates").header("Content-Type", "application/connect+json").body(framed).send().await.map_err(|e| e.without_url())?;
        if !reply.status().is_success() {
            bail!("StreamAgentStateUpdates: {}", reply.status());
        }
        let mut frames = Frames::default();
        while let Some(chunk) = reply.chunk().await.map_err(|e| e.without_url())? {
            frames.push(&chunk);
            while let Some((last, frame)) = frames.next()? {
                if last {
                    if let Some(error) = frame["error"]["message"].as_str() {
                        bail!("{error}");
                    }
                    return Ok(());
                }
                if updates.send(Update::State(conversation.to_owned(), frame["update"].clone())).is_err() {
                    return Ok(());
                }
            }
        }
        Ok(())
    }
}

enum Update {
    State(String, Value),
    Ended(String, String),
}

/// Os quadros do Connect: um byte de marcas, o tamanho em 4 bytes e o JSON.
#[derive(Default)]
struct Frames {
    buffer: Vec<u8>,
}

impl Frames {
    fn push(&mut self, bytes: &[u8]) {
        self.buffer.extend_from_slice(bytes);
    }

    /// O próximo quadro inteiro, e se ele é o do fim do stream.
    fn next(&mut self) -> anyhow::Result<Option<(bool, Value)>> {
        let Some(head) = self.buffer.first_chunk::<5>() else { return Ok(None) };
        let size = u32::from_be_bytes([head[1], head[2], head[3], head[4]]) as usize;
        if size > MAX_FRAME || head[0] & 1 != 0 {
            bail!("quadro inesperado do hub");
        }
        let last = head[0] & 2 != 0;
        if self.buffer.len() < 5 + size {
            return Ok(None);
        }
        let frame = serde_json::from_slice(&self.buffer[5..5 + size]).context("quadro ilegível do hub")?;
        self.buffer.drain(..5 + size);
        Ok(Some((last, frame)))
    }
}

/// O modelo do hub para o pedido, pelo id do catálogo, pelo da família (`gemini-4-neon`) ou pelo nome. Com esforço, o da mesma
/// família com ele. A família sem esforço segue a CLI no modo por turno (conferido com a 1.6.5): o padrão geral (`main`), se ele
/// for dela, ou o `medium`.
fn pick_model<'a>(models: &'a [Value], wanted: &str, effort: Option<&str>, main: Option<&str>) -> Option<&'a Value> {
    // O `settings.json` do `agy` guarda o nome como ele era ("Gemini 4 Neon (High)"), que vira o id (`gemini-4-neon-high`).
    let find = |id: &str| models.iter().find(|m| m["modelId"] == id || m["label"] == id).or_else(|| models.iter().find(|m| m["modelId"] == agy_slug(id)));
    let base = find(wanted).and_then(|m| m["modelId"].as_str()).unwrap_or(wanted);
    let with_effort = effort.and_then(|effort| {
        let family = agy_variant(base).map_or(base, |(family, _)| family);
        find(&format!("{family}-{effort}"))
    });
    let of_family = |id: &str| agy_variant(id).is_some_and(|(family, _)| family == wanted);
    with_effort
        .or_else(|| find(wanted))
        .or_else(|| main.filter(|id| of_family(id)).and_then(find))
        .or_else(|| find(&format!("{wanted}-medium")))
        .or_else(|| models.iter().find(|m| m["modelId"].as_str().is_some_and(of_family)))
}

/// Os modelos do hub e o que a tarefa pediu: o esforço escolhe a variante, e pode mudar no meio da conversa.
#[derive(Default)]
struct Models {
    config: Value,
    wanted: Option<String>,
    /// O padrão da configuração do usuário.
    default: Option<String>,
}

impl Models {
    fn choose(&self, effort: Option<&str>) -> anyhow::Result<Value> {
        let models = self.config["clientModelConfigs"].as_array().map(Vec::as_slice).unwrap_or_default();
        let main = &self.config["defaultOverrideModelConfig"]["modelOrAlias"];
        let main_id = models.iter().find(|m| m["modelOrAlias"] == *main).and_then(|m| m["modelId"].as_str());
        let model = match self.wanted.as_deref() {
            Some(wanted) => pick_model(models, wanted, effort, main_id).with_context(|| format!("o hub não conhece o modelo {wanted}"))?["modelOrAlias"].clone(),
            None => self
                .default
                .as_deref()
                .and_then(|d| pick_model(models, d, effort, main_id))
                .or_else(|| pick_model(models, main_id?, effort, main_id))
                .map_or_else(|| main.clone(), |m| m["modelOrAlias"].clone()),
        };
        if !model.is_object() {
            bail!("o hub não disse que modelos tem; confira o login com `agy login --status`");
        }
        Ok(model)
    }
}

/// O que a configuração do usuário no `agy` diz: o modelo padrão e as regras que negam.
fn user_settings(home: Option<&Path>) -> (Option<String>, Vec<String>) {
    let read = |path: &str| -> Option<Value> { serde_json::from_slice(&std::fs::read(home?.join(path)).ok()?).ok() };
    let settings = read(".gemini/antigravity-cli/settings.json").unwrap_or(Value::Null);
    let deny = settings["permissions"]["deny"].as_array().into_iter().flatten().filter_map(|r| r.as_str().map(str::to_owned)).collect();
    (settings["model"].as_str().filter(|m| !m.is_empty()).map(str::to_owned), deny)
}

/// O que vai em toda mensagem da conversa.
#[derive(Clone)]
struct Session {
    id: String,
    model: Value,
    models: std::sync::Arc<Models>,
    read_only: bool,
    deny: Vec<String>,
    workspace: Vec<String>,
    compact_at: Option<u64>,
}

fn folder_uri(path: &str) -> Option<String> {
    reqwest::Url::from_file_path(path).ok().map(String::from)
}

impl Session {
    fn grants(&self, read_only: bool) -> Value {
        let mut deny = self.deny.clone();
        let allow: &[&str] = if read_only {
            deny.extend(["command(*)", "write_file(*)"].map(String::from));
            &["mcp(agent_vision/*)"]
        } else {
            &["command(*)", "write_file(*)", "read_file(*)", "mcp(*)"]
        };
        json!({ "allow": allow, "deny": deny })
    }

    /// O modelo, as regras e as pastas, que vão em todo pedido que pode chamar o modelo.
    fn config(&self, read_only: bool) -> Value {
        let mut config = json!({
            "plannerConfig": {
                "conversational": {},
                "requestedModel": self.model,
                "toolConfig": { "permissionConfig": { "effectiveGrants": self.grants(read_only) } },
            },
            "dynamicWorkspaceUris": self.workspace,
        });
        // O acesso total roda sem a sandbox do terminal, que tira a rede e o `~/.config` dos comandos. Sem o campo, vale a
        // configuração do usuário no Antigravity.
        if !read_only {
            config["plannerConfig"]["toolConfig"]["runCommand"] = json!({ "enableTerminalSandbox": false });
        }
        // O hub ignora a `AGY_CLI_AUTO_COMPACT_OVERRIDE`. O `tokenThreshold`, do mesmo grupo, não compactou (1.6.4).
        if let Some(tokens) = self.compact_at {
            config["checkpointConfig"] = json!({ "maxTokenLimit": tokens });
        }
        config
    }

    /// O pedido `SendUserCascadeMessage` de uma mensagem do daemon, sempre com o modelo, as regras e as pastas.
    /// `command`: o comando de barra que abre o texto, e o resto dele.
    fn message(&mut self, line: &Value, steer: bool, command: Option<(Value, String)>) -> Value {
        for dir in line["dirs"].as_array().into_iter().flatten().filter_map(Value::as_str).filter_map(folder_uri) {
            if !self.workspace.contains(&dir) {
                self.workspace.push(dir);
            }
        }
        let mut items = vec![json!({ "text": line["text"] })];
        if let Some((info, rest)) = command {
            items = vec![json!({ "item": { "slashCommand": { "info": info } } })];
            if !rest.is_empty() {
                items.push(json!({ "text": format!(" {rest}") }));
            }
        }
        let mut body = json!({
            "cascadeId": self.id,
            "items": items,
            "cascadeConfig": self.config(self.read_only),
        });
        // O campo `images` é aceito e ignorado: a imagem só chega ao modelo por `media`.
        let media: Vec<Value> = line["images"].as_array().into_iter().flatten().filter_map(inline_image).collect();
        if !media.is_empty() {
            body["media"] = json!(media);
        }
        if steer {
            body["deliveryStrategy"] = json!("MESSAGE_DELIVERY_STRATEGY_NEXT_INVOCATION");
        }
        body
    }
}

/// O texto de um item de uma mensagem do usuário, como ele a escreveu.
fn said_by(item: &Value) -> Option<String> {
    let command = item["item"]["slashCommand"]["info"]["name"].as_str().map(|name| format!("/{name}"));
    command.or_else(|| item["text"].as_str().map(str::to_owned))
}

/// Os comandos de barra da conversa, pedidos ao hub uma vez: o que ele diz de cada um. O comando sem instrução para o modelo
/// (`/compact`) não funciona numa mensagem.
type Commands = Arc<tokio::sync::OnceCell<Vec<Value>>>;

async fn load_commands<'a>(commands: &'a Commands, hub: &Hub, config: Value) -> &'a [Value] {
    let ask = async || {
        let reply = hub.call("GetSlashCommands", &json!({ "cascadeConfig": config })).await?;
        let works = |c: &&Value| c["info"]["name"].is_string() && c["info"]["modelFacingText"].as_str().is_some_and(|t| !t.is_empty());
        anyhow::Ok(reply["commands"].as_array().into_iter().flatten().filter(works).cloned().collect())
    };
    match commands.get_or_try_init(ask).await {
        Ok(list) => list,
        Err(e) => {
            eprintln!("av agy-hub: sem os comandos de barra: {e:#}");
            &[]
        }
    }
}

fn step_is(step: &Value, kind: &str) -> bool {
    step["type"].as_str().is_some_and(|t| t.strip_prefix("CORTEX_STEP_TYPE_") == Some(kind))
}

/// Os pedidos que não são um turno. Fora de [`Bridge`]: correm à parte, com uma cópia do que não muda.
struct Aside {
    hub: Hub,
    session: Session,
}

impl Aside {
    async fn steps(&self, id: &str) -> anyhow::Result<Vec<Value>> {
        let reply = self.hub.call("GetCascadeTrajectorySteps", &json!({ "cascadeId": id })).await?;
        Ok(reply["steps"].as_array().cloned().unwrap_or_default())
    }

    async fn answer(self, line: &Value) -> anyhow::Result<Value> {
        let id = self.session.id.clone();
        let step = || line["step"].as_u64().context("pedido sem o passo");
        match line["type"].as_str().unwrap_or_default() {
            "mcp" => self.hub.call("GetMcpServerStates", &json!({})).await,
            "messages" => {
                let steps = self.steps(&id).await?;
                // O passo de volta é o anterior ao da mensagem: o hub mantém o que recebe.
                let messages: Vec<Value> = steps
                    .iter()
                    .enumerate()
                    .filter(|(_, s)| step_is(s, "USER_INPUT"))
                    .map(|(i, s)| {
                        let said: Vec<String> = s["userInput"]["items"].as_array().into_iter().flatten().filter_map(said_by).collect();
                        json!({ "step": i.saturating_sub(1), "text": said.concat() })
                    })
                    .collect();
                Ok(json!({ "messages": messages }))
            }
            "revert_preview" => {
                let reply = self.hub.call("GetRevertPreview", &json!({ "cascadeId": id, "stepIndex": step()? })).await?;
                let files: Vec<String> = reply["codeEditPreviews"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|p| p["fileUri"].as_str())
                    .map(|uri| reqwest::Url::parse(uri).ok().and_then(|u| u.to_file_path().ok()).map_or_else(|| uri.to_owned(), |p| p.display().to_string()))
                    .collect();
                Ok(json!({ "filesChanged": files }))
            }
            "revert" => {
                let mut body = json!({ "cascadeId": id, "stepIndex": step()?, "overrideConfig": self.session.config(self.session.read_only) });
                if line["files"] != true {
                    body["conversationOnly"] = json!(true);
                }
                self.hub.call("RevertToCascadeStep", &body).await?;
                Ok(json!({}))
            }
            "fork" => Ok(json!({ "session": self.copy(&id).await? })),
            "side" => {
                let copy = self.copy(&id).await?;
                let answer = tokio::time::timeout(SIDE_TIMEOUT, self.ask(&copy, line["text"].as_str().unwrap_or_default())).await;
                // Com o prazo vencido ela ainda pode estar respondendo.
                if !matches!(answer, Ok(Ok(_))) {
                    let _ = self.hub.call("ForceStopCascadeTree", &json!({ "conversationId": copy })).await;
                }
                if let Err(e) = self.hub.call("DeleteCascadeTrajectory", &json!({ "cascadeId": copy })).await {
                    eprintln!("av agy-hub: a cópia da pergunta paralela ficou na lista de conversas: {e:#}");
                }
                Ok(json!({ "response": answer.context("sem resposta no prazo")?? }))
            }
            other => bail!("pedido desconhecido: {other}"),
        }
    }

    /// Uma cópia da conversa até o último passo que não é uma mensagem do usuário: o hub recusa um pedido sem resposta.
    async fn copy(&self, id: &str) -> anyhow::Result<String> {
        let steps = self.steps(id).await?;
        let at = steps.iter().rposition(|s| !step_is(s, "USER_INPUT")).context("a conversa ainda não tem uma resposta")?;
        let reply = self.hub.call("ForkConversation", &json!({ "sourceCascadeId": id, "forkAtStepIndex": at })).await?;
        Ok(reply["newCascadeId"].as_str().context("o hub não disse a cópia que abriu")?.to_owned())
    }

    /// Pergunta à cópia, só leitura, e espera a resposta.
    async fn ask(&self, copy: &str, question: &str) -> anyhow::Result<String> {
        let before = self.steps(copy).await?.len();
        let body = json!({ "cascadeId": copy, "items": [{ "text": question }], "cascadeConfig": self.session.config(true) });
        self.hub.call("SendUserCascadeMessage", &body).await?;
        loop {
            tokio::time::sleep(SIDE_POLL).await;
            let steps = self.steps(copy).await?;
            let Some(last) = steps.get(before..).and_then(<[Value]>::last) else { continue };
            let done = last["status"].as_str().is_some_and(|s| s.ends_with("_DONE"));
            if step_is(last, "ERROR_MESSAGE") {
                bail!("o Antigravity falhou ao responder");
            }
            if done && step_is(last, "PLANNER_RESPONSE")
                && let Some(text) = last["plannerResponse"]["response"].as_str().filter(|t| !t.trim().is_empty())
                && self.hub.call("GetCascadeTrajectory", &json!({ "cascadeId": copy })).await?["status"].as_str().is_some_and(|s| s.ends_with("_IDLE"))
            {
                return Ok(text.trim().to_owned());
            }
        }
    }
}

fn inline_image(image: &Value) -> Option<Value> {
    use base64::Engine;
    let path = image["path"].as_str()?;
    if std::fs::metadata(path).ok()?.len() > MAX_IMAGE {
        return None;
    }
    let data = base64::engine::general_purpose::STANDARD.encode(std::fs::read(path).ok()?);
    Some(json!({ "mimeType": image["mime"], "inlineData": data }))
}

/// Maior saída de ferramenta lida do arquivo em que o hub a deixou.
const MAX_OUTPUT_FILE: u64 = 1 << 20;

/// A saída grande de uma ferramenta vem como um arquivo da conversa: põe o texto no lugar. Só da pasta de conversas do
/// Antigravity.
fn inline_output(line: &mut Value, home: Option<&Path>) {
    let Some(info) = line.pointer_mut("/step_update/tool_info") else { return };
    let Some(uri) = info["output_uri"].as_str().map(str::to_owned) else { return };
    let read = || {
        let path = std::fs::canonicalize(reqwest::Url::parse(&uri).ok()?.to_file_path().ok()?).ok()?;
        let conversations = std::fs::canonicalize(home?.join(".gemini/antigravity-cli/brain")).ok()?;
        let small = std::fs::metadata(&path).ok()?.len() <= MAX_OUTPUT_FILE;
        (small && path.starts_with(conversations)).then(|| std::fs::read_to_string(path).ok()).flatten()
    };
    info["output"] = json!(read().unwrap_or_else(|| format!("A saída ficou em {uri}")));
    if let Some(info) = info.as_object_mut() {
        info.remove("output_uri");
    }
}

fn say(line: &Value) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{line}");
    let _ = out.flush();
}

fn hub_line(kind: &str, mut rest: Value) -> Value {
    rest["type"] = json!(kind);
    json!({ "event": "hub", "hub": rest })
}

/// As últimas linhas de erro do hub, para dizer por que ele não abriu. A que leva o endereço com o token fica de fora.
type Tail = Arc<Mutex<VecDeque<String>>>;

fn drain(stdout: tokio::process::ChildStdout, stderr: tokio::process::ChildStderr) -> Tail {
    let tail = Tail::default();
    tokio::spawn(async move {
        let (mut out, mut sink) = (stdout, [0u8; 4096]);
        while matches!(out.read(&mut sink).await, Ok(n) if n > 0) {}
    });
    let kept = tail.clone();
    tokio::spawn(async move {
        let mut lines = BufReader::new(stderr).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            if line.trim().is_empty() || line.contains("#t=") {
                continue;
            }
            let mut kept = kept.lock().unwrap_or_else(|p| p.into_inner());
            kept.push_back(line.chars().take(300).collect());
            if kept.len() > 5 {
                kept.pop_front();
            }
        }
    });
    tail
}

async fn start(options: &Options) -> anyhow::Result<(Hub, tokio::process::Child)> {
    // A porta livre é escolhida aqui e pode ser tomada até o hub abrir: tenta de novo com outra.
    let mut last = anyhow::anyhow!("o hub não abriu");
    for _ in 0..2 {
        match start_once(options).await {
            Ok(started) => return Ok(started),
            Err(e) => last = e,
        }
        if !format!("{last:#}").contains("address already in use") {
            break;
        }
    }
    Err(last)
}

async fn start_once(options: &Options) -> anyhow::Result<(Hub, tokio::process::Child)> {
    let port = std::net::TcpListener::bind(("127.0.0.1", 0))?.local_addr()?.port();
    let token = uuid::Uuid::new_v4().to_string();
    let mut cmd = tokio::process::Command::from(av_core::process::agent_command(&options.agy));
    av_core::process::no_window(&mut cmd);
    // Sem `process::spawn`: ele daria ao hub um grupo só dele, e encerrar a árvore da ponte o deixaria vivo.
    let mut child = cmd
        .args(["--hub", &format!("--hub-port={port}"), "--app_data_dir=antigravity-cli"])
        .env(TOKEN_ENV, &token)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .context("o agy não abriu")?;
    let (Some(stdout), Some(stderr)) = (child.stdout.take(), child.stderr.take()) else { bail!("o agy abriu sem saída") };
    let tail = drain(stdout, stderr);
    // Direto, sem o proxy do ambiente: o endereço é desta máquina, e o token não pode sair dela.
    let http = reqwest::Client::builder().no_proxy().build()?;
    let hub = Hub { http, base: format!("http://127.0.0.1:{port}"), token };
    let deadline = Instant::now() + START_TIMEOUT;
    loop {
        if hub.call("Heartbeat", &json!({})).await.is_ok() {
            return Ok((hub, child));
        }
        if let Some(status) = child.try_wait()? {
            tokio::time::sleep(Duration::from_millis(50)).await;
            let said = tail.lock().unwrap_or_else(|p| p.into_inner()).iter().cloned().collect::<Vec<_>>().join(" | ");
            bail!("o agy --hub saiu com {status}: {said}");
        }
        if Instant::now() > deadline {
            bail!("o agy --hub não respondeu em {} s", START_TIMEOUT.as_secs());
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

/// Encerra o turno que o hub retoma sozinho ao carregar a conversa. O hub anterior pode ter fechado antes de gravar o fim do
/// último turno, o que leva até 1 s, mesmo saindo por conta própria. O novo então o reabre (uns 20 ms depois do
/// `LoadTrajectory`), gasta uma resposta que ninguém pediu, e a mensagem seguinte entra nele, com o modelo e o esforço antigos
/// (conferido com a 1.6.5). Sem nada retomado, os pedidos não fazem nada.
async fn drop_resumed(hub: &Hub, id: &str) {
    tokio::time::sleep(RESUME_WINDOW).await;
    let stopped = async {
        hub.call("CancelCascadeInvocation", &json!({ "cascadeId": id })).await?;
        hub.call("WaitForConversationFullyIdle", &json!({ "conversationId": id })).await
    };
    match tokio::time::timeout(RESUME_STOP, stopped).await {
        Ok(Ok(_)) => {}
        Ok(Err(e)) => eprintln!("av agy-hub: {e:#}"),
        Err(_) => eprintln!("av agy-hub: o turno retomado não parou a tempo"),
    }
}

/// Abre a conversa: o modelo, as regras e a conversa nova ou a retomada.
async fn open(hub: &Hub, options: &Options) -> anyhow::Result<(Session, HashMap<String, String>)> {
    let config = hub.call("GetCascadeModelConfigData", &json!({})).await?;
    let models = config["clientModelConfigs"].as_array().cloned().unwrap_or_default();
    let (default, deny) = user_settings(av_core::paths::home().as_deref());
    let choice = Models { config, wanted: options.model.clone(), default };
    let model = choice.choose(options.effort.as_deref())?;
    let names = models.iter().filter_map(|m| Some((m["modelOrAlias"]["model"].as_str()?.to_owned(), m["modelId"].as_str()?.to_owned()))).collect();
    let cwd = std::env::current_dir()?;
    let workspace: Vec<String> = std::iter::once(cwd.display().to_string()).chain(options.dirs.iter().cloned()).filter_map(|d| folder_uri(&d)).collect();
    let id = match &options.conversation {
        Some(id) => {
            hub.call("LoadTrajectory", &json!({ "cascadeId": id })).await?;
            drop_resumed(hub, id).await;
            id.clone()
        }
        None => {
            let started = hub.call("StartCascade", &json!({ "workspaceUris": workspace, "source": "CORTEX_TRAJECTORY_SOURCE_CASCADE_CLIENT" })).await?;
            started["cascadeId"].as_str().context("o hub não disse a conversa que abriu")?.to_owned()
        }
    };
    Ok((Session { id, model, models: std::sync::Arc::new(choice), read_only: options.read_only, deny, workspace, compact_at: options.compact_at }, names))
}

struct Bridge {
    hub: Hub,
    session: Session,
    translator: Translator,
    updates: mpsc::UnboundedSender<Update>,
    out: mpsc::UnboundedSender<Value>,
    commands: Commands,
    /// Quedas seguidas da conversa de cada subagent.
    drops: HashMap<String, u32>,
    /// A conversa voltou a um ponto anterior: o que o tradutor já mostrou não vale mais, e a mudança que a própria volta causa
    /// pareceria um turno. A ponte se cala até o daemon fechá-la.
    reverted: bool,
}

impl Bridge {
    fn say(&self, line: Value) {
        let _ = self.out.send(line);
    }

    /// Faz o que o tradutor pediu. `Err`: o processo não pode seguir.
    async fn act(&mut self, acts: Vec<Act>) -> anyhow::Result<()> {
        let mut queue = VecDeque::from(acts);
        while let Some(act) = queue.pop_front() {
            match act {
                Act::Line(mut line) => {
                    inline_output(&mut line, av_core::paths::home().as_deref());
                    self.say(line);
                }
                Act::Follow(child) => {
                    tokio::spawn(self.hub.clone().follow(child, self.updates.clone()));
                }
                Act::Answer { conversation, interaction } => {
                    let body = json!({ "cascadeId": conversation, "interaction": interaction });
                    if let Err(e) = self.hub.call("HandleCascadeUserInteraction", &body).await {
                        // O pedido pode ter sido cancelado no meio do caminho.
                        self.say(hub_line("error", json!({ "message": format!("o Antigravity não aceitou a resposta a um pedido dele ({e:#})") })));
                    }
                }
                Act::Breach(tool) => {
                    self.say(hub_line("error", json!({ "message": format!("o Antigravity executou {tool} numa tarefa só leitura; a sessão foi encerrada") })));
                    bail!("o bloqueio do só leitura não valeu");
                }
                Act::Stuck(reason) => {
                    // Com um turno aberto, o motivo é o do fim dele.
                    if !self.translator.failing(&reason) {
                        self.say(hub_line("error", json!({ "message": reason })));
                    }
                    let (acts, stopped) = self.interrupt().await;
                    stopped.context("o hub não parou o turno")?;
                    queue.extend(acts);
                }
            }
        }
        Ok(())
    }

    /// A conversa de um subagent parou de chegar. Sem ela, um pedido dele ficaria sem resposta: pede de novo e, se não der,
    /// para o turno.
    async fn dropped(&mut self, child: String, reason: &str) -> anyhow::Result<()> {
        if !self.translator.follows(&child) {
            return Ok(());
        }
        let drops = self.drops.entry(child.clone()).or_default();
        *drops += 1;
        if *drops > FOLLOW_RETRIES {
            return self.act(vec![Act::Stuck(format!("a ponte perdeu a conversa de um subagent do Antigravity: {reason}"))]).await;
        }
        let (hub, updates) = (self.hub.clone(), self.updates.clone());
        tokio::spawn(async move {
            tokio::time::sleep(FOLLOW_DELAY).await;
            hub.follow(child, updates).await;
        });
        Ok(())
    }

    /// Para o turno, os comandos em segundo plano e os subagents. O cancelamento simples deixa vivo o comando de um
    /// subagent (conferido com o 1.6.2), então a árvore inteira para em seguida.
    /// `Err`: o hub não confirmou, e só encerrando o processo.
    async fn interrupt(&mut self) -> (Vec<Act>, anyhow::Result<()>) {
        let acts = self.translator.cancelling();
        let id = &self.session.id;
        if let Err(e) = self.hub.call("CancelCascadeInvocation", &json!({ "cascadeId": id, "killBackgroundTasks": true })).await {
            eprintln!("av agy-hub: {e:#}");
        }
        let stopped = self.hub.call("ForceStopCascadeTree", &json!({ "conversationId": id })).await;
        (acts, stopped.map(|_| ()))
    }

    async fn send(&mut self, line: &Value, message: Sent) -> Vec<Act> {
        let steer = matches!(message, Sent::Steer(_));
        let command = match line["text"].as_str().and_then(av_core::adapters::split_command) {
            Some((name, rest)) => {
                let known = load_commands(&self.commands, &self.hub, self.session.config(self.session.read_only)).await;
                known.iter().find(|c| c["info"]["name"] == name).map(|c| (c["info"].clone(), rest.to_owned()))
            }
            None => None,
        };
        let body = self.session.message(line, steer, command);
        self.translator.sending(message.clone());
        let outcome = self.hub.call("SendUserCascadeMessage", &body).await;
        if let Sent::Steer(uuid) = &message {
            self.say(hub_line("steer", json!({ "uuid": uuid, "accepted": outcome.is_ok() })));
        }
        match outcome {
            Ok(_) => Vec::new(),
            Err(e) => self.translator.refused(&message, &format!("o Antigravity não recebeu a mensagem: {e:#}")),
        }
    }

    /// Uma linha do daemon.
    async fn input(&mut self, line: &Value) -> anyhow::Result<()> {
        let id = line["id"].as_str().unwrap_or_default().to_owned();
        let acts = match line["type"].as_str() {
            Some("user") => self.send(line, Sent::Turn).await,
            Some("steer") => self.send(line, Sent::Steer(line["uuid"].as_str().unwrap_or_default().to_owned())).await,
            Some("interrupt") => {
                let (acts, stopped) = self.interrupt().await;
                self.say(hub_line("response", json!({ "id": id, "error": stopped.err().map(|e| format!("{e:#}")) })));
                acts
            }
            Some("context") => {
                self.say(hub_line("response", json!({ "id": id, "data": self.translator.context() })));
                Vec::new()
            }
            Some("effort") => {
                let outcome = self.session.models.choose(line["effort"].as_str()).map(|model| self.session.model = model);
                self.say(hub_line("response", json!({ "id": id, "error": outcome.err().map(|e| format!("{e:#}")) })));
                Vec::new()
            }
            Some("stop_task") => {
                // O id é `<conversa>/task-<passo>`.
                let step = line["task_id"].as_str().and_then(|t| t.rsplit_once("task-")?.1.parse::<u64>().ok());
                let outcome = match step {
                    Some(step) => self.hub.call("CancelCascadeSteps", &json!({ "cascadeId": self.session.id, "stepIndices": [step] })).await.map(|_| ()),
                    None => Err(anyhow::anyhow!("comando desconhecido")),
                };
                self.say(hub_line("response", json!({ "id": id, "error": outcome.err().map(|e| format!("{e:#}")) })));
                Vec::new()
            }
            Some("control_response") => {
                let reply = &line["response"];
                self.translator.answer(reply["request_id"].as_str().unwrap_or_default(), &reply["response"]).into_iter().collect()
            }
            Some("mcp" | "side" | "messages" | "revert_preview" | "revert" | "fork") => {
                self.reverted |= line["type"] == "revert";
                let aside = Aside { hub: self.hub.clone(), session: self.session.clone() };
                let (out, line) = (self.out.clone(), line.clone());
                tokio::spawn(async move {
                    let reply = match aside.answer(&line).await {
                        Ok(data) => json!({ "id": id, "data": data }),
                        Err(e) => json!({ "id": id, "error": format!("{e:#}") }),
                    };
                    let _ = out.send(hub_line("response", reply));
                });
                Vec::new()
            }
            _ => {
                eprintln!("av agy-hub: linha desconhecida do daemon");
                Vec::new()
            }
        };
        self.act(acts).await
    }
}

/// Conversa com o daemon por `input` e `out` até a entrada fechar ou o hub sair (`exited` diz como).
async fn talk(
    hub: Hub,
    session: Session,
    translator: Translator,
    input: impl tokio::io::AsyncBufRead + Unpin,
    out: mpsc::UnboundedSender<Value>,
    exited: impl Future<Output = String>,
) -> anyhow::Result<()> {
    let (updates, mut states) = mpsc::unbounded_channel();
    tokio::spawn(hub.clone().follow(session.id.clone(), updates.clone()));
    let commands = Commands::default();
    {
        let (hub, config, commands, out) = (hub.clone(), session.config(session.read_only), commands.clone(), out.clone());
        tokio::spawn(async move {
            let about = |c: &Value| json!({ "name": c["info"]["name"], "description": c["description"], "skill": c["info"]["type"] == "SLASH_COMMAND_TYPE_SKILL" });
            let list: Vec<Value> = load_commands(&commands, &hub, config).await.iter().map(about).collect();
            if !list.is_empty() {
                let _ = out.send(hub_line("commands", json!({ "commands": list })));
            }
        });
    }
    let mut bridge = Bridge { hub, session, translator, updates, out, commands, drops: HashMap::new(), reverted: false };
    bridge.say(json!({ "event": "init", "conversation_id": bridge.session.id }));
    let mut lines = input.lines();
    let mut announced = false;
    let mut unread_since: Option<Instant> = None;
    tokio::pin!(exited);
    loop {
        let unread_at = unread_since.map(|at| at + UNREAD_GRACE);
        tokio::select! {
            // Nenhuma mensagem vai antes do primeiro estado: ele separa o que já estava na conversa.
            line = lines.next_line(), if announced => match line {
                Ok(Some(line)) if line.trim().is_empty() => {}
                Ok(Some(line)) => match serde_json::from_str(&line) {
                    Ok(line) => bridge.input(&line).await?,
                    Err(_) => eprintln!("av agy-hub: linha ilegível do daemon"),
                },
                Ok(None) | Err(_) => return Ok(()),
            },
            Some(update) = states.recv() => match update {
                Update::State(..) if bridge.reverted => {}
                Update::State(conversation, state) => {
                    bridge.drops.remove(&conversation);
                    let acts = bridge.translator.update(&conversation, &state);
                    bridge.act(acts).await?;
                    if !announced && bridge.translator.ready() {
                        announced = true;
                        bridge.say(hub_line("ready", json!({})));
                    }
                }
                Update::Ended(conversation, reason) if conversation == bridge.session.id => {
                    if !announced {
                        bridge.say(hub_line("ready", json!({ "error": reason })));
                    }
                    bail!("o hub parou de mandar a conversa: {reason}");
                }
                Update::Ended(child, reason) => bridge.dropped(child, &reason).await?,
            },
            how = &mut exited => bail!("o agy --hub saiu ({how})"),
            () = tokio::time::sleep_until(unread_at.unwrap_or_else(Instant::now)), if unread_at.is_some() => {
                let acts = bridge.translator.give_up();
                bridge.act(acts).await?;
            }
        }
        unread_since = if bridge.translator.stalled() { unread_since.or_else(|| Some(Instant::now())) } else { None };
    }
}

/// Atende até a entrada fechar ou o hub sair.
pub async fn serve(options: Options) -> anyhow::Result<()> {
    let opened = async {
        let (hub, child) = start(&options).await?;
        let (session, names) = open(&hub, &options).await?;
        anyhow::Ok((hub, child, session, names))
    };
    let (hub, mut child, session, names) = match opened.await {
        Ok(opened) => opened,
        Err(e) => {
            say(&hub_line("ready", json!({ "error": format!("{e:#}") })));
            return Err(e);
        }
    };
    let (out, mut lines) = mpsc::unbounded_channel();
    let writer = tokio::spawn(async move {
        while let Some(line) = lines.recv().await {
            say(&line);
        }
    });
    let id = session.id.clone();
    let translator = Translator::new(id.clone(), options.read_only, options.ask, names);
    let exited = async { child.wait().await.map_or_else(|e| e.to_string(), |s| s.to_string()) };
    let outcome = talk(hub.clone(), session, translator, BufReader::new(tokio::io::stdin()), out, exited).await;
    // Fechando no meio de um turno, nada segue rodando.
    if child.try_wait().ok().flatten().is_none() {
        let body = json!({ "conversationId": id });
        let _ = tokio::time::timeout(Duration::from_secs(2), hub.call("ForceStopCascadeTree", &body)).await;
        let _ = child.start_kill();
        let _ = tokio::time::timeout(Duration::from_secs(1), child.wait()).await;
    }
    flushed(writer).await;
    outcome
}

/// O que a ponte já disse sai antes de ela sair. Um pedido ainda sem resposta (uma pergunta paralela leva até alguns minutos)
/// também segura a saída, e o daemon já foi embora: ele não a prende além de [`FLUSH_LIMIT`].
async fn flushed(writer: tokio::task::JoinHandle<()>) {
    let _ = tokio::time::timeout(FLUSH_LIMIT, writer).await;
}

#[cfg(test)]
mod tests;
