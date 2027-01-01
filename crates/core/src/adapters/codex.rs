//! Codex.
//!
//! - **Dois modos, um leitor de itens.** O `codex exec --json` (modo por turno) e o `codex app-server` (sessão viva)
//!   contam as mesmas ferramentas com nomes de campo diferentes: [`item_started`] e [`item_completed`] leem os dois, para
//!   a conversa sair igual. A chamada aparece quando o item começa e o resultado a completa pelo mesmo id.
//! - **Só a thread da tarefa.** Os subagents do Codex rodam em outras threads da mesma conexão: o aviso com outro
//!   `threadId` não é deste turno.
//! - **Os tokens são o total da sessão** nos dois modos (`Result.cumulative`); o `last` da sessão viva é o da última
//!   chamada ao modelo e só serve ao tamanho do contexto.
//! - **O `turn/interrupt` não encerra o comando**, e um turno pode acabar com um rodando. Os comandos abertos são contados
//!   em [`CodexLiveState`]; quem os encerra são os pedidos `thread/backgroundTerminals/*`, da API experimental
//!   (conferido com o 0.179.0). Quando um comando desses acaba, o Codex não abre turno.
//! - **O raciocínio e a resposta podem chegar misturados** (`concurrent_reasoning_summaries`): cada um tem o próprio texto
//!   parcial, e o do raciocínio não aparece por cima de uma resposta que já começou.
//! - **Os pedidos da CLI** levam um `id` que recomeça a cada processo: no log vai um id com a chamada junto, e
//!   [`CodexLiveState`] guarda o original para a resposta. Só a pergunta da thread da tarefa espera o usuário.

use super::*;
use crate::model::{Autonomy, BackgroundTask, Cumulative, PlanItem, PlanStatus, StopReason};

pub(super) struct Codex;

impl Adapter for Codex {
    fn missing_session(&self, line: &str, id: &str) -> bool {
        line == format!("Error: thread/resume: thread/resume failed: no rollout found for thread id {id} (code -32600)")
    }

    fn invocation(&self, spec: &TaskSpec, program: PathBuf, turn: &Turn) -> Invocation {
        codex_invocation(spec, program, turn)
    }

    fn plan_tool(&self, _turn: &Turn) -> Option<&'static str> {
        Some("update_plan")
    }

    fn parse(&self, v: &Value, state: &mut ParseState) -> Option<Vec<EventKind>> {
        parse_codex(v, state)
    }

    fn ignored(&self) -> &'static [&'static str] {
        CODEX_IGNORED
    }

    fn interactive_tools(&self, o: &Orchestration) -> (Vec<String>, Vec<(String, String)>) {
        mcp_args(o)
    }

    fn stream_name(&self, v: &Value) -> String {
        let kind = crate::formats::type_name(&v["type"]);
        if kind.starts_with("item.") { format!("{kind}/{}", crate::formats::type_name(&v["item"]["type"])) } else { kind }
    }

    /// O `apply_patch` que falha só aparece no stderr: nenhum item do stream conta.
    fn parse_stderr(&self, line: String) -> EventKind {
        match line.find("apply_patch verification failed") {
            Some(at) => EventKind::Error { message: line[at..].to_owned() },
            None => EventKind::Stderr { line },
        }
    }

    fn after_turn(&self, probe: &SessionProbe) -> Option<TurnExtras> {
        let home = probe.codex_home.as_deref()?;
        let mut extras = codex_session(probe).unwrap_or_default();
        if let Some(since) = probe.turn_started {
            extras.images = crate::sessions::codex_generated_images(home, &probe.session, since);
        }
        Some(extras)
    }

    /// Sem as imagens: só o total da sessão importa aqui.
    fn session_tokens(&self, probe: &SessionProbe) -> Option<TokenUsage> {
        codex_session(probe)?.session_tokens
    }

    fn login_status_args(&self) -> Option<&'static [&'static str]> {
        Some(&["login", "status"])
    }

    /// `Logged in using ChatGPT`, `Logged in using an API key - sk-…` (a chave sai mascarada, e mesmo
    /// assim não é lida) ou `Not logged in`, no stderr, depois de avisos.
    fn parse_login_status(&self, success: bool, output: &str) -> Option<(LoginState, Option<LoginMethod>)> {
        let line = output.lines().map(str::trim).find(|l| l.starts_with("Logged in") || l.starts_with("Not logged in"))?;
        if !success || line.starts_with("Not logged in") {
            return Some((LoginState::LoggedOut, None));
        }
        let method = if line.contains("ChatGPT") {
            LoginMethod::Subscription
        } else if line.contains("API key") {
            LoginMethod::ApiKey
        } else {
            LoginMethod::Other
        };
        Some((LoginState::LoggedIn, Some(method)))
    }
}

/// Tipos da saída `--json` do Codex que não viram evento (`tipo` ou `item.*/item.type`).
const CODEX_IGNORED: &[&str] = &[
    // Começo do turno: sem dados; o fim (`turn.completed`) traz o uso.
    "turn.started",
    // Itens que só interessam quando terminam (`item.completed`); a lista de tarefas vira `Plan` em qualquer fase.
    "item.started/*",
    "item.updated/*",
];

/// Modelo, limites e tokens do fim do arquivo da sessão.
fn codex_session(probe: &SessionProbe) -> Option<TurnExtras> {
    crate::sessions::codex_turn(probe.codex_home.as_deref()?, &probe.session, probe.turn_started)
}

/// A lista de tarefas que o Codex mantém (`todo_list`), inteira: o plano dele. Ele só diz feito ou não; o primeiro
/// não feito depois de um feito é o passo em andamento.
fn codex_plan(item: &Value) -> EventKind {
    let mut items: Vec<PlanItem> = item["items"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|i| {
            let text = i["text"].as_str().map(str::trim).filter(|t| !t.is_empty())?.to_owned();
            let status = if i["completed"] == true { PlanStatus::Completed } else { PlanStatus::Pending };
            Some(PlanItem { text, status })
        })
        .collect();
    if items.iter().any(|i| i.status == PlanStatus::Completed)
        && let Some(next) = items.iter_mut().find(|i| i.status == PlanStatus::Pending)
    {
        next.status = PlanStatus::InProgress;
    }
    EventKind::Plan { items }
}


fn codex_invocation(spec: &TaskSpec, program: PathBuf, turn: &Turn) -> Invocation {
    // `exec resume` não aceita -s nem -C: a sandbox vai por config e o
    // diretório vem do current_dir do processo.
    let mut args: Vec<String> = match &turn.resume {
        None => vec![
            "exec".into(),
            "--json".into(),
            "--skip-git-repo-check".into(),
            "-C".into(),
            spec.cwd.clone(),
        ],
        Some(_) => vec![
            "exec".into(),
            "resume".into(),
            "--json".into(),
            "--skip-git-repo-check".into(),
        ],
    };
    let sandbox = match spec.autonomy {
        Autonomy::ReadOnly => Some("read-only"),
        Autonomy::Full => None,
    };
    match (sandbox, &turn.resume) {
        (None, _) => args.push("--dangerously-bypass-approvals-and-sandbox".into()),
        (Some(mode), None) => args.extend(["-s".into(), mode.into()]),
        (Some(mode), Some(_)) => args.extend(["-c".into(), format!("sandbox_mode=\"{mode}\"")]),
    }
    if let Some(model) = non_empty(&spec.model) {
        args.extend(["-m".into(), model.to_string()]);
    }
    if let Some(effort) = effort(spec) {
        args.extend(["-c".into(), format!("model_reasoning_effort=\"{effort}\"")]);
    }
    args.extend(plan_args());
    let persona = persona(spec, turn);
    let instructions = persona.as_deref().map(instructions_arg).filter(|arg| arg.len() <= MAX_INSTRUCTIONS_ARG);
    let in_prompt = persona.filter(|_| instructions.is_none() && turn.resume.is_none());
    args.extend(instructions.into_iter().flat_map(|arg| ["-c".to_owned(), arg]));
    let mut env = Vec::new();
    if let Some(o) = &turn.orchestration {
        let (mcp, token) = mcp_args(o);
        args.extend(mcp);
        env = token;
    }
    // `--image` aceita vários valores: com `=` e vírgula ele não engole os argumentos seguintes. SVG e AVIF vão pelo
    // caminho no prompt, como texto e PDF.
    let images: Vec<&str> = turn.attachments.iter().filter(|a| a.is_model_image()).map(|a| a.path.as_str()).collect();
    if !images.is_empty() {
        args.push(format!("--image={}", images.join(",")));
    }
    if let Some(session) = &turn.resume {
        args.push(session.clone());
    }
    // "-" = ler instruções do stdin.
    args.push("-".into());

    let prompt = turn.prompt_with_paths(true);
    let stdin = match in_prompt {
        Some(persona) => format!("{persona}\n\n{prompt}"),
        None => prompt,
    };
    Invocation {
        program,
        args,
        stdin,
        env,
    }
}

/// Maior instrução que vai por argumento. A linha de comando do Windows para em 32.767 caracteres; acima disto, a função e as
/// instruções abrem o primeiro prompt.
const MAX_INSTRUCTIONS_ARG: usize = 24_000;

/// A função e as instruções como mensagem de desenvolvedor, o mesmo que o `developerInstructions` da sessão viva: no prompt,
/// quem lê a conversa pelos hooks as toma por texto do usuário. Vai em todo turno, e a CLI não a repete na conversa retomada
/// (conferido com a 0.180.0). Fica no lugar da `developer_instructions` do `config.toml`, como na sessão viva.
fn instructions_arg(persona: &str) -> String {
    // Um texto JSON é um texto TOML, menos pelo DEL, que o TOML não aceita solto.
    format!("developer_instructions={}", serde_json::json!(persona)).replace('\u{7f}', "\\u007f")
}

/// O servidor MCP da tarefa no Codex, pelo `-c`, e o token no ambiente.
fn mcp_args(o: &Orchestration) -> (Vec<String>, Vec<(String, String)>) {
    let args = vec![
        "-c".into(),
        format!("mcp_servers.{MCP_SERVER}.url=\"{}\"", o.url),
        // O Codex lê o token da variável e manda `Authorization: Bearer`.
        "-c".into(),
        format!("mcp_servers.{MCP_SERVER}.bearer_token_env_var=\"{MCP_TOKEN_ENV}\""),
        // `wait` segura a chamada até as subtarefas terminarem; o padrão do Codex é 60 s.
        "-c".into(),
        format!("mcp_servers.{MCP_SERVER}.tool_timeout_sec=600"),
        // Sem terminal ninguém aprova a chamada, e o `exec` recusa o que pede aprovação.
        "-c".into(),
        format!("mcp_servers.{MCP_SERVER}.default_tools_approval_mode=\"approve\""),
    ];
    (args, vec![token_env(o)])
}

/// `None` quando a linha não é de um tipo que o parser lê.
fn parse_codex(v: &Value, state: &mut ParseState) -> Option<Vec<EventKind>> {
    let mut out = Vec::new();
    let item = &v["item"];
    if item["type"] == "todo_list" && matches!(v["type"].as_str(), Some("item.started" | "item.updated" | "item.completed")) {
        return Some(vec![codex_plan(item)]);
    }
    match v["type"].as_str() {
        Some("thread.started") => {
            if let Some(id) = v["thread_id"].as_str() {
                out.push(EventKind::SessionStarted {
                    session_id: id.to_string(),
                    model: None,
                    commands: Vec::new(), command_details: Vec::new(),
                });
            }
        }
        Some("item.started") => return item_started(item, state),
        Some("item.completed") => match item["type"].as_str() {
            Some("agent_message") => {
                if let Some(text) = item["text"].as_str() {
                    state.last_message = Some(text.to_string());
                }
                push_text(&mut out, item["text"].as_str(), false);
            }
            Some("reasoning") => push_text(&mut out, item["text"].as_str(), true),
            Some("error") => out.push(EventKind::Error {
                message: item["message"].as_str().unwrap_or("erro").to_string(),
            }),
            _ => return item_completed(item, state),
        },
        Some("turn.completed") => out.push(EventKind::Result {
            text: state.last_message.clone(),
            is_error: false,
            cost_usd: None,
            duration_ms: None,
            tokens: codex_tokens(&v["usage"]),
            model: None,
            stop: None,
            by_model: Vec::new(),
            // O `usage` do fim do turno é o total da sessão.
            cumulative: Cumulative { cost: false, tokens: true },
        }),
        Some("turn.failed") => out.push(EventKind::Result {
            text: v["error"]["message"].as_str().map(String::from),
            is_error: true,
            cost_usd: None,
            duration_ms: None,
            tokens: None,
            model: None,
            stop: Some(StopReason::Error),
            by_model: Vec::new(),
            cumulative: Cumulative::default(),
        }),
        Some("error") => {
            let message = v["message"].as_str().unwrap_or("erro");
            out.push(reconnecting(message, None).unwrap_or_else(|| EventKind::Error { message: message.to_owned() }));
        }
        _ => return None,
    }
    Some(out)
}

/// O aviso de nova tentativa do Codex (`Reconnecting... 2/5`): o número dela e o máximo só vêm no texto. `details` é o
/// erro do provedor, que a sessão viva manda à parte e o modo por turno põe entre parênteses.
fn reconnecting(message: &str, details: Option<&str>) -> Option<EventKind> {
    let rest = message.strip_prefix("Reconnecting...")?.trim_start();
    let (count, tail) = rest.split_once(' ').unwrap_or((rest, ""));
    let (attempt, max) = count.split_once('/').map_or((None, None), |(a, b)| (a.parse().ok(), b.parse().ok()));
    let tail = tail.trim();
    let tail = tail.strip_prefix('(').and_then(|t| t.strip_suffix(')')).unwrap_or(tail);
    let reason = details.unwrap_or(tail).trim();
    Some(EventKind::Retry { attempt, max, delay_ms: None, reason: (!reason.is_empty()).then(|| reason.to_owned()) })
}

/// O campo de um item pelo nome do modo por turno (`exit_code`) ou pelo da sessão viva (`exitCode`).
fn either<'a>(item: &'a Value, snake: &str, camel: &str) -> &'a Value {
    if item[snake].is_null() { &item[camel] } else { &item[snake] }
}

/// A chamada de ferramenta de um item, igual nos dois modos. `None`: o item não é uma ferramenta.
fn item_call(item: &Value) -> Option<(&'static str, String, Value)> {
    Some(match item["type"].as_str()? {
        "command_execution" | "commandExecution" => ("command", "shell".into(), json!({ "command": item["command"] })),
        "mcp_tool_call" | "mcpToolCall" => {
            let name = format!("{}.{}", item["server"].as_str().unwrap_or("mcp"), item["tool"].as_str().unwrap_or("tool"));
            ("mcp", name, item["arguments"].clone())
        }
        "file_change" | "fileChange" => ("files", "file_change".into(), file_changes(&item["changes"])),
        "web_search" | "webSearch" => ("search", "web_search".into(), json!({ "query": item["query"] })),
        // Os dois jeitos de dizer que um subagent nasceu. Com o nome e os campos da ferramenta do Codex; `threads` diz
        // quais sessões são as dele.
        "collab_tool_call" | "collabAgentToolCall" if matches!(item["tool"].as_str(), Some("spawn_agent" | "spawnAgent")) => {
            let threads = either(item, "receiver_thread_ids", "receiverThreadIds");
            ("spawn", "spawn_agent".into(), json!({ "message": item["prompt"], "threads": threads }))
        }
        "subAgentActivity" if item["kind"] == "started" => {
            ("spawn", "spawn_agent".into(), json!({ "task_name": item["agentPath"], "threads": [item["agentThreadId"]] }))
        }
        _ => return None,
    })
}

/// Marca as threads da chamada como vistas; `false`: todas já eram, e a chamada já está na conversa.
fn new_threads(input: &Value, state: &mut ParseState) -> bool {
    let threads: Vec<&str> = input["threads"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    let new = threads.iter().filter(|t| state.spawned.insert((**t).to_owned())).count();
    threads.is_empty() || new > 0
}

/// A resposta de uma chamada que abriu subagents: o que o Codex diz de cada um. Ela só confirma o começo.
fn spawn_states(item: &Value) -> String {
    let states = either(item, "agents_states", "agentsStates").as_object();
    let messages = states.into_iter().flatten().filter_map(|(_, state)| state["message"].as_str());
    messages.filter(|m| !m.trim().is_empty()).collect::<Vec<_>>().join("\n\n")
}

/// Os arquivos de uma edição como `{path, kind, added?, removed?}`. A sessão viva manda o tipo dentro de um objeto e o
/// diff junto: dele só saem as contagens.
fn file_changes(changes: &Value) -> Value {
    let Some(list) = changes.as_array() else { return changes.clone() };
    list.iter()
        .map(|change| {
            let Some(kind) = change["kind"]["type"].as_str() else { return change.clone() };
            let mut file = json!({ "path": change["path"], "kind": kind });
            if let Some(to) = change["kind"]["move_path"].as_str() {
                file["move_path"] = to.into();
            }
            if let Some(diff) = change["diff"].as_str() {
                // O cabeçalho vem antes do primeiro `@@`. Dali em diante, `--- x` é uma linha `-- x` apagada.
                let hunks = diff.lines().position(|l| l.starts_with("@@"));
                let count = |sign: char| {
                    let header = if sign == '+' { "+++ " } else { "--- " };
                    diff.lines().skip(hunks.unwrap_or(0)).filter(|l| l.starts_with(sign) && (hunks.is_some() || !l.starts_with(header))).count()
                };
                // Arquivo criado ou apagado: o `diff` é o conteúdo inteiro, sem sinais.
                let (added, removed) = match kind {
                    "add" => (diff.lines().count(), 0),
                    "delete" => (0, diff.lines().count()),
                    _ => (count('+'), count('-')),
                };
                file["added"] = added.into();
                file["removed"] = removed.into();
            }
            file
        })
        .collect()
}

/// Um item começou: a ferramenta aparece já. A busca que ainda não diz o que procura espera o fim dela.
fn item_started(item: &Value, state: &mut ParseState) -> Option<Vec<EventKind>> {
    let (kind, name, input) = item_call(item)?;
    let Some(id) = str_field(&item["id"]) else { return Some(Vec::new()) };
    if kind == "search" && item["query"].as_str().is_none_or(|q| q.trim().is_empty()) {
        return Some(Vec::new());
    }
    // O subagent que ainda não tem thread espera o fim da chamada: é por ela que o app abre a conversa dele.
    if kind == "spawn" && (input["threads"].as_array().is_none_or(Vec::is_empty) || !new_threads(&input, state)) {
        return Some(Vec::new());
    }
    state.calls.insert(id.clone());
    Some(vec![EventKind::ToolCall { id: Some(id), name, input, parent: None, script: None, full_content: None }])
}

/// Um item acabou: o resultado da ferramenta, com a chamada antes se o começo dela não apareceu.
fn item_completed(item: &Value, state: &mut ParseState) -> Option<Vec<EventKind>> {
    let (kind, name, input) = item_call(item)?;
    let id = str_field(&item["id"]);
    let mut out = Vec::new();
    if kind == "spawn" && !new_threads(&input, state) && !id.as_ref().is_some_and(|id| state.calls.contains(id)) {
        return Some(out);
    }
    if !id.as_ref().is_some_and(|id| state.calls.remove(id)) {
        out.push(EventKind::ToolCall { id: id.clone(), name, input, parent: None, script: None, full_content: None });
    }
    let failed = matches!(item["status"].as_str(), Some("failed" | "declined"));
    out.push(match kind {
        "command" => {
            let failed = failed || either(item, "exit_code", "exitCode").as_i64().is_some_and(|c| c != 0);
            let output = either(item, "aggregated_output", "aggregatedOutput").as_str().unwrap_or_default();
            tool_result(id, output, failed, None, Vec::new())
        }
        "mcp" => {
            let error = &item["error"];
            // A ferramenta que responde `isError` falha com o `error` nulo: o motivo está no `result`.
            let content = match error {
                Value::Null => &item["result"],
                error if error["message"].is_string() => &error["message"],
                error => error,
            };
            tool_result_of(id, content, failed || !error.is_null(), None)
        }
        "search" => tool_result_of(id, &item["results"], failed, None),
        "spawn" => tool_result(id, &spawn_states(item), failed, None, Vec::new()),
        // O que mudou já está na chamada.
        _ => tool_result(id, "", failed, None, Vec::new()),
    });
    Some(out)
}


/// `usage` do `turn.completed` do Codex (`cached_input_tokens` já está dentro de `input_tokens`).
pub(crate) fn codex_tokens(usage: &serde_json::Value) -> Option<TokenUsage> {
    Some(TokenUsage {
        input: usage["input_tokens"].as_u64()?,
        output: usage["output_tokens"].as_u64().unwrap_or(0),
        cached: usage["cached_input_tokens"].as_u64().unwrap_or(0),
        cache_write: usage["cache_write_input_tokens"].as_u64().unwrap_or(0),
    })
}

// ------------------------------------------------------------------------------------------------- sessão viva (app-server)

/// Estado da sessão viva do `codex app-server`: guarda o `threadId` aberto na conexão, o `turnId` do turno
/// em andamento (para `turn/interrupt` e `turn/steer`), o modelo e o total de tokens da sessão informado pelo servidor.
#[derive(Default, Debug)]
pub(crate) struct CodexLiveState {
    pub(crate) thread_id: Option<String>,
    pub(crate) turn_id: Option<String>,
    pub(crate) model: Option<String>,
    /// O total da sessão no último aviso deste turno.
    pub(crate) total: Option<TokenUsage>,
    pub(crate) partial: String,
    /// O item de raciocínio sendo escrito.
    thinking: Thinking,
    /// Os comandos que começaram e não acabaram.
    commands: Vec<Command>,
    /// Os pedidos da CLI ainda abertos: o id no log e o do JSON-RPC.
    requests: Vec<(String, Value)>,
}

/// O resumo do raciocínio até agora.
#[derive(Debug, Default)]
struct Thinking {
    item: String,
    part: u64,
    text: String,
}

impl Thinking {
    /// Junta um pedaço. As partes do resumo saem em linhas separadas, como no item completo.
    fn push(&mut self, item: &str, part: u64, delta: &str) {
        if self.item != item {
            *self = Self { item: item.to_owned(), part, text: String::new() };
        } else if self.part != part {
            self.part = part;
            self.text.push('\n');
        }
        self.text.push_str(delta);
    }
}

/// Um comando do Codex em andamento.
#[derive(Debug)]
struct Command {
    /// O id do item: o da chamada no log e o do comando em segundo plano no app.
    item: String,
    /// O id com que o `thread/backgroundTerminals/terminate` o encerra.
    process: String,
    text: String,
    /// O turno acabou com ele rodando.
    background: bool,
}

impl CodexLiveState {
    /// O id do JSON-RPC de um pedido aberto.
    fn rpc_id(&self, request_id: &str) -> Value {
        self.requests.iter().find(|(id, _)| id == request_id).map_or(Value::Null, |(_, rpc)| rpc.clone())
    }

    /// Os comandos que ficaram rodando depois do turno.
    fn background(&self) -> Vec<BackgroundTask> {
        self.commands
            .iter()
            .filter(|c| c.background)
            .map(|c| BackgroundTask { task_id: c.item.clone(), kind: Some("local_bash".into()), description: Some(c.text.clone()) })
            .collect()
    }
}

/// Liga o `update_plan`, que o Codex não oferece por padrão ao modelo (conferido com o 0.179.0, no `exec` e no
/// `app-server`, pelo pedido que ele manda ao provedor).
fn plan_args() -> Vec<String> {
    if super::agent_plan() { vec!["-c".into(), "tools.update_plan.enabled=true".into()] } else { Vec::new() }
}

/// Deixa o agent perguntar no meio do turno. Fora do modo de planejamento, a CLI só aceita com este recurso, que ela marca como
/// em desenvolvimento (conferido com o 0.179.0).
pub(crate) const ASK_ARG: &str = "features.default_mode_request_user_input=true";

/// A resposta do usuário a uma pergunta: `input` é o do pedido, com `answers` pelo texto de cada uma. O que não é uma das
/// opções vai como a TUI do Codex manda um texto escrito.
pub(crate) fn live_answer(state: &CodexLiveState, request_id: &str, input: &Value) -> String {
    let answers = input["questions"].as_array().into_iter().flatten().filter_map(|q| {
        let answer = input["answers"][q["question"].as_str()?].as_str()?;
        let option = q["options"].as_array().into_iter().flatten().any(|o| o["label"] == answer);
        Some((q["id"].as_str()?.to_owned(), if option { answer.to_owned() } else { user_note(answer) }))
    });
    answer_line(state, request_id, answers)
}

/// Fecha uma pergunta sem escolha. Sem respostas, o modelo segue pelo próprio julgamento; `written` é o texto que o usuário
/// escreveu no lugar das opções, e só ele vai como resposta: nada do daemon passa por fala do usuário.
pub(crate) fn live_skip(state: &CodexLiveState, request: &claude::session::PermissionRequest, written: Option<&str>) -> String {
    let ids = request.input["questions"].as_array().into_iter().flatten().filter_map(|q| q["id"].as_str());
    answer_line(state, &request.request_id, written.into_iter().flat_map(|text| ids.clone().map(move |id| (id.to_owned(), user_note(text)))))
}

fn user_note(text: &str) -> String {
    format!("user_note: {text}")
}

fn answer_line(state: &CodexLiveState, request_id: &str, answers: impl Iterator<Item = (String, String)>) -> String {
    let answers: serde_json::Map<String, Value> = answers.map(|(id, answer)| (id, json!({ "answers": [answer] }))).collect();
    json!({ "jsonrpc": "2.0", "id": state.rpc_id(request_id), "result": { "answers": answers } }).to_string()
}

/// Recusa um pedido que o agent-vision não atende.
pub(crate) fn live_refuse(state: &CodexLiveState, request_id: &str, message: &str) -> String {
    json!({ "jsonrpc": "2.0", "id": state.rpc_id(request_id), "error": { "code": -32601, "message": message } }).to_string()
}

/// Um pedido da CLI (`id` e `method`): a pergunta da thread da tarefa vai ao usuário, e o resto é recusado, senão a CLI
/// esperaria para sempre.
fn server_request(rpc_id: &Value, method: &str, params: &Value, live: &mut CodexLiveState) -> claude::session::Frame {
    use claude::session::{Frame, PermissionRequest};
    let item = params["itemId"].as_str().unwrap_or("codex");
    let request_id = format!("{item}-{}", rpc_id.as_str().map_or_else(|| rpc_id.to_string(), str::to_owned));
    live.requests.push((request_id.clone(), rpc_id.clone()));
    let ours = params["threadId"].as_str() == live.thread_id.as_deref();
    let questions = params["questions"].as_array().filter(|q| !q.is_empty());
    // A resposta fica no log da tarefa: uma pergunta que pede segredo não vai ao usuário.
    match questions.filter(|q| ours && method == "item/tool/requestUserInput" && q.iter().all(|q| q["isSecret"] != true)) {
        Some(questions) => Frame::Permission(PermissionRequest {
            request_id,
            tool: crate::model::QUESTION_TOOL.into(),
            input: json!({ "questions": questions }),
            suggestions: Vec::new(),
            tool_use_id: str_field(&params["itemId"]),
            description: None,
        }),
        None => Frame::Unsupported { request_id, subtype: method.to_owned() },
    }
}

fn codex_sandbox_mode(spec: &TaskSpec) -> &'static str {
    match spec.autonomy {
        Autonomy::ReadOnly => "read-only",
        Autonomy::Full => "danger-full-access",
    }
}

/// Processo persistente do Codex (`codex app-server`), falando JSON-RPC 2.0 sobre stdio.
pub(crate) fn live_invocation(spec: &TaskSpec, program: PathBuf, turn: &Turn) -> Invocation {
    let mut args: Vec<String> = vec![
        "app-server".into(),
        "-c".into(),
        format!("sandbox_mode=\"{}\"", codex_sandbox_mode(spec)),
    ];
    if let Some(model) = non_empty(&spec.model) {
        args.extend(["-c".into(), format!("model=\"{model}\"")]);
    }
    if let Some(effort) = effort(spec) {
        args.extend(["-c".into(), format!("model_reasoning_effort=\"{effort}\"")]);
    }
    args.extend(plan_args());
    if claude::answerable(spec, turn) {
        args.extend(["-c".into(), ASK_ARG.into()]);
    }
    let mut env = Vec::new();
    if let Some(o) = &turn.orchestration {
        let (mcp, token) = mcp_args(o);
        args.extend(mcp);
        env = token;
    }
    Invocation { program, args, stdin: String::new(), env }
}

/// O processo `app-server` serve para o próximo turno se os argumentos de processo (`-c`, MCP, sandbox) e o
/// ambiente não mudaram; o esforço muda por [`live_set_effort`].
pub(crate) fn live_reconcile(current: &Invocation, next: &Invocation) -> claude::session::Reconcile {
    live::reconcile_effort(AgentKind::Codex, current, next, |args| args.iter().map(|a| a.to_string()).collect())
}

/// O esforço dos turnos seguintes da thread. O do turno em andamento não muda: o `turn/settings/update` depende de um
/// recurso que a CLI marca como em desenvolvimento (0.179.0).
pub(crate) fn live_set_effort(id: &str, state: &CodexLiveState, effort: &str) -> Option<String> {
    let params = json!({ "threadId": state.thread_id.as_deref()?, "effort": effort });
    Some(json!({ "jsonrpc": "2.0", "id": id, "method": "thread/settings/update", "params": params }).to_string())
}

pub(crate) fn live_initialize_line(id: &str) -> String {
    serde_json::json!({
        "jsonrpc": "2.0",
        "id": id,
        "method": "initialize",
        "params": {
            "clientInfo": { "name": "agent-vision", "version": env!("CARGO_PKG_VERSION") },
            // Os pedidos `thread/backgroundTerminals/*`.
            "capabilities": { "experimentalApi": true }
        }
    })
    .to_string()
}

pub(crate) fn live_initialized_line() -> String {
    serde_json::json!({ "jsonrpc": "2.0", "method": "initialized" }).to_string()
}

/// Abre uma thread nova (`thread/start`) ou retoma uma existente (`thread/resume`) no `codex app-server`.
pub(crate) fn live_thread_line(id: &str, spec: &TaskSpec, turn: &Turn) -> String {
    let mut params = serde_json::Map::new();
    params.insert("cwd".into(), serde_json::json!(spec.cwd));
    params.insert("sandbox".into(), serde_json::json!(codex_sandbox_mode(spec)));
    params.insert("approvalPolicy".into(), serde_json::json!("never"));
    if let Some(model) = non_empty(&spec.model) {
        params.insert("model".into(), serde_json::json!(model));
    }
    let method = if let Some(thread_id) = &turn.resume {
        params.insert("threadId".into(), serde_json::json!(thread_id));
        "thread/resume"
    } else {
        if let Some(persona) = persona(spec, turn) {
            params.insert("developerInstructions".into(), serde_json::json!(persona));
        }
        "thread/start"
    };
    serde_json::json!({
        "jsonrpc": "2.0",
        "id": id,
        "method": method,
        "params": params,
    })
    .to_string()
}

/// O usuário escolheu o resumo do raciocínio (até `none`) no `config.toml` do Codex, no topo ou num perfil.
pub(crate) fn chooses_summary(home: Option<&Path>) -> bool {
    const KEY: &str = "model_reasoning_summary";
    let config = home.and_then(|home| std::fs::read_to_string(home.join("config.toml")).ok()).and_then(|text| text.parse::<toml::Table>().ok());
    config.is_some_and(|config| {
        let profiles = config.get("profiles").and_then(toml::Value::as_table);
        config.contains_key(KEY) || profiles.is_some_and(|all| all.values().any(|profile| profile.get(KEY).is_some()))
    })
}

/// O `input` de uma mensagem: o texto, com os anexos que a CLI lê pelo caminho, e as imagens.
fn live_input(turn: &Turn) -> Value {
    let mut input = vec![json!({ "type": "text", "text": turn.prompt_with_paths(true) })];
    input.extend(turn.attachments.iter().filter(|a| a.is_model_image()).map(|a| json!({ "type": "localImage", "path": a.path })));
    Value::Array(input)
}

/// Põe a mensagem `uuid` no turno em andamento (`turn/steer`), sem parar o comando. A CLI recusa se `turn_id` já
/// acabou; aceita, ela confirma a leitura com um item `userMessage` que leva o `uuid` em `clientId`.
pub(crate) fn live_steer(turn: &Turn, uuid: &str, thread_id: &str, turn_id: &str) -> String {
    json!({
        "jsonrpc": "2.0",
        "id": live::steer_id(uuid),
        "method": "turn/steer",
        "params": { "threadId": thread_id, "expectedTurnId": turn_id, "clientUserMessageId": uuid, "input": live_input(turn) }
    })
    .to_string()
}

/// Encerra um comando em segundo plano pelo id do item. `None`: ele já acabou.
pub(crate) fn live_stop_command(id: &str, state: &CodexLiveState, item: &str) -> Option<String> {
    let command = state.commands.iter().find(|c| c.item == item)?;
    let params = json!({ "threadId": state.thread_id.as_deref()?, "processId": command.process });
    Some(json!({ "jsonrpc": "2.0", "id": id, "method": "thread/backgroundTerminals/terminate", "params": params }).to_string())
}

/// Encerra todos os comandos da thread, também o que o turno interrompido deixou rodando.
pub(crate) fn live_stop_commands(id: &str, state: &CodexLiveState) -> Option<String> {
    let params = json!({ "threadId": state.thread_id.as_deref()? });
    Some(json!({ "jsonrpc": "2.0", "id": id, "method": "thread/backgroundTerminals/clean", "params": params }).to_string())
}

/// O pedido das skills que valem em `cwd`.
pub(crate) fn live_skills_line(id: &str, cwd: &str) -> String {
    json!({ "jsonrpc": "2.0", "id": id, "method": "skills/list", "params": { "cwds": [cwd] } }).to_string()
}

/// Os comandos da TUI do Codex que o `app-server` tem como pedido, e as skills ligadas.
fn slash_commands(result: &Value) -> Vec<live::SlashCommand> {
    let skills = result["data"].as_array().into_iter().flatten().flat_map(|e| e["skills"].as_array().into_iter().flatten());
    let skills = skills.filter(|s| s["enabled"] != false).filter_map(|s| {
        let short = [&s["interface"]["shortDescription"], &s["shortDescription"]].into_iter().find(|d| d.is_string());
        let command = live::SlashCommand::named(str_field(&s["name"])?).described(short.unwrap_or(&s["description"]));
        Some(live::SlashCommand { path: Some(str_field(&s["path"])?), skill: true, ..command })
    });
    ["compact", "review"].map(live::SlashCommand::named).into_iter().chain(skills).collect()
}

/// Inicia um turno (`turn/start`) na thread aberta do `codex app-server`.
/// `uuid`: o id da mensagem, que a CLI guarda no `clientId` dela.
///
/// O `app-server` não lê comandos no texto: `/compact` e `/review` são pedidos próprios, que também abrem um turno, e a skill
/// vai como um item ao lado da menção (`$nome`).
pub(crate) fn live_turn_message(spec: &TaskSpec, turn: &Turn, thread_id: &str, uuid: &str, commands: &[live::SlashCommand]) -> String {
    let id = format!("turn-{uuid}");
    let mut input = live_input(turn);
    if let Some((command, rest)) = live::command_of(commands, &turn.prompt) {
        let request = |method: &str, params: Value| json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }).to_string();
        match (command.name.as_str(), &command.path) {
            (name, Some(path)) => {
                let mentioned = Turn { prompt: format!("${name} {rest}").trim_end().to_owned(), ..turn.clone() };
                input = live_input(&mentioned);
                if let Some(items) = input.as_array_mut() {
                    items.push(json!({ "type": "skill", "name": name, "path": path }));
                }
            }
            ("compact", None) => return request("thread/compact/start", json!({ "threadId": thread_id })),
            ("review", None) => {
                let target = if rest.is_empty() { json!({ "type": "uncommittedChanges" }) } else { json!({ "type": "custom", "instructions": rest }) };
                return request("review/start", json!({ "threadId": thread_id, "target": target }));
            }
            _ => {}
        }
    }
    let mut params = serde_json::Map::new();
    params.insert("clientUserMessageId".into(), serde_json::json!(uuid));
    params.insert("threadId".into(), serde_json::json!(thread_id));
    params.insert("input".into(), input);
    if let Some(model) = non_empty(&spec.model) {
        params.insert("model".into(), serde_json::json!(model));
    }
    if let Some(effort) = effort(spec) {
        params.insert("effort".into(), serde_json::json!(effort));
    }
    serde_json::json!({
        "jsonrpc": "2.0",
        "id": id,
        "method": "turn/start",
        "params": params,
    })
    .to_string()
}

pub(crate) fn live_interrupt(id: &str, thread_id: &str, turn_id: &str) -> String {
    serde_json::json!({
        "jsonrpc": "2.0",
        "id": id,
        "method": "turn/interrupt",
        "params": { "threadId": thread_id, "turnId": turn_id }
    })
    .to_string()
}

fn app_server_tokens(usage: &serde_json::Value) -> Option<TokenUsage> {
    Some(TokenUsage {
        input: usage["inputTokens"].as_u64()?,
        output: usage["outputTokens"].as_u64().unwrap_or(0),
        cached: usage["cachedInputTokens"].as_u64().unwrap_or(0),
        cache_write: usage["cacheWriteInputTokens"].as_u64().unwrap_or(0),
    })
}

/// Interpreta uma linha JSON-RPC do `codex app-server` em eventos do domínio e quadros da sessão viva.
pub(crate) fn read_live_line(text: &str, state: &mut ParseState, live: &mut CodexLiveState) -> claude::session::Line {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(text) else {
        return claude::session::Line { events: vec![EventKind::Raw { line: text.to_owned() }], frame: None };
    };
    // Resposta a um pedido nosso (`id` sem `method`).
    if v.get("method").is_none() && v.get("id").is_some() {
        let request_id = v["id"]
            .as_str()
            .map(str::to_owned)
            .or_else(|| v["id"].as_u64().map(|n| n.to_string()))
            .unwrap_or_default();
        if let Some(uuid) = live::steered(&request_id) {
            let accepted = v.get("error").is_none_or(Value::is_null);
            return claude::session::Line { events: Vec::new(), frame: Some(claude::session::Frame::Steer { uuid, accepted }) };
        }
        if let Some(err) = v.get("error").filter(|e| !e.is_null()) {
            let message = err["message"].as_str().unwrap_or("erro no codex app-server").to_owned();
            // Falha no `turn/start` (ids de turno começam com `turn-`): encerra o turno como erro.
            if request_id.starts_with("turn-") {
                return claude::session::Line {
                    events: vec![
                        EventKind::Error { message: message.clone() },
                        EventKind::Result {
                            text: Some(message),
                            is_error: true,
                            cost_usd: None,
                            duration_ms: None,
                            tokens: None,
                            model: live.model.clone(),
                            stop: Some(StopReason::Error),
                            by_model: Vec::new(),
                            cumulative: Cumulative::default(),
                        },
                    ],
                    frame: Some(claude::session::Frame::TurnEnded(claude::session::TurnEnd::default())),
                };
            }
            return claude::session::Line {
                events: Vec::new(),
                frame: Some(claude::session::Frame::Response {
                    request_id,
                    outcome: Err(claude::session::ControlError { message, code: None }),
                }),
            };
        }
        let result = v.get("result").cloned().unwrap_or(serde_json::Value::Null);
        if request_id == live::COMMANDS_ID {
            state.commands = Some(slash_commands(&result));
        }
        if let Some(tid) = result["thread"]["id"].as_str() {
            live.thread_id = Some(tid.to_owned());
        }
        if let Some(model) = result["model"].as_str().filter(|m| !m.is_empty()) {
            live.model = Some(model.to_owned());
        }
        if let Some(turn_id) = result["turn"]["id"].as_str() {
            live.turn_id = Some(turn_id.to_owned());
        }
        return claude::session::Line {
            events: Vec::new(),
            frame: Some(claude::session::Frame::Response { request_id, outcome: Ok(result) }),
        };
    }

    let Some(method) = v["method"].as_str() else {
        return claude::session::Line { events: Vec::new(), frame: None };
    };
    let params = &v["params"];
    if let Some(id) = v.get("id").filter(|id| !id.is_null()) {
        return claude::session::Line { events: Vec::new(), frame: Some(server_request(id, method, params, live)) };
    }
    let mut events = Vec::new();
    let mut frame = None;
    // O aviso de outra thread (um subagent) não é deste turno: o fim dele não acaba o nosso, nem os tokens contam aqui.
    let thread = params["threadId"].as_str().or_else(|| params["thread"]["id"].as_str());
    if thread.zip(live.thread_id.as_deref()).is_some_and(|(theirs, ours)| theirs != ours) {
        return claude::session::Line { events, frame };
    }
    match method {
        "thread/started" => {
            if let Some(tid) = params["thread"]["id"].as_str() {
                live.thread_id = Some(tid.to_owned());
                events.push(EventKind::SessionStarted {
                    session_id: tid.to_owned(),
                    model: live.model.clone(),
                    commands: Vec::new(), command_details: Vec::new(),
                });
            }
        }
        "turn/started" => {
            // O `/review` corre num turno dentro do que o pedido abriu: quem acaba, e quem se interrompe, é o de fora.
            if let Some(turn_id) = params["turn"]["rootTurnId"].as_str().or(params["turn"]["id"].as_str()) {
                live.turn_id = Some(turn_id.to_owned());
            }
            live.partial.clear();
            live.thinking = Thinking::default();
            live.total = None;
            frame = Some(claude::session::Frame::TurnStarted { session_id: live.thread_id.clone() });
        }
        "item/agentMessage/delta" => {
            if let Some(delta) = params["delta"].as_str().filter(|d| !d.is_empty()) {
                live.partial.push_str(delta);
                events.push(EventKind::Partial { thinking: false, text: live.partial.clone() });
            }
        }
        "item/reasoning/summaryTextDelta" => {
            if let (Some(item), Some(delta)) = (params["itemId"].as_str(), params["delta"].as_str().filter(|d| !d.is_empty())) {
                live.thinking.push(item, params["summaryIndex"].as_u64().unwrap_or(0), delta);
                if live.partial.is_empty() {
                    events.push(EventKind::Partial { thinking: true, text: live.thinking.text.clone() });
                }
            }
        }
        // Respondido por nós, ou a CLI desistiu (o turno acabou).
        "serverRequest/resolved" => {
            if let Some(at) = live.requests.iter().position(|(_, rpc)| *rpc == params["requestId"]) {
                frame = Some(claude::session::Frame::RequestCancelled { request_id: live.requests.remove(at).0 });
            }
        }
        "thread/tokenUsage/updated" => {
            let tu = &params["tokenUsage"];
            if let Some(last) = app_server_tokens(&tu["last"]) {
                let window = tu["modelContextWindow"].as_u64();
                events.push(EventKind::Context { used: Some(last.input + last.output), window });
            }
            live.total = app_server_tokens(&tu["total"]).or(live.total);
        }
        "turn/plan/updated" => {
            let items = params["plan"].as_array().into_iter().flatten().filter_map(|step| {
                let text = step["step"].as_str().map(str::trim).filter(|t| !t.is_empty())?.to_owned();
                let status = match step["status"].as_str() {
                    Some("completed") => PlanStatus::Completed,
                    Some("inProgress") => PlanStatus::InProgress,
                    _ => PlanStatus::Pending,
                };
                Some(PlanItem { text, status })
            });
            events.push(EventKind::Plan { items: items.collect() });
        }
        // Com `willRetry` falso, o erro vem também no `turn/completed`.
        "error" if params["willRetry"] == true => {
            let message = params["error"]["message"].as_str().unwrap_or_default();
            let details = params["error"]["additionalDetails"].as_str();
            events.push(reconnecting(message, details).unwrap_or_else(|| EventKind::Retry {
                attempt: None,
                max: None,
                delay_ms: None,
                reason: Some(details.unwrap_or(message).to_owned()).filter(|r| !r.trim().is_empty()),
            }));
        }
        "item/started" => {
            let item = &params["item"];
            if item["type"] == "userMessage" {
                // A nossa mensagem do meio do turno chegou ao modelo.
                frame = str_field(&item["clientId"]).map(|uuid| claude::session::Frame::SteerRead { uuid: Some(uuid) });
            } else if let Some(started) = item_started(item, state) {
                events = started;
                if let (Some(id), Some(process)) = (str_field(&item["id"]), str_field(&item["processId"])) {
                    let text = item["commandActions"][0]["command"].as_str().or(item["command"].as_str()).unwrap_or_default().to_owned();
                    state.running.start(&id, &text);
                    // O item já é o id na lista do segundo plano.
                    state.running.detach(&id, &id, None);
                    live.commands.push(Command { item: id, process, text, background: false });
                }
            }
        }
        "item/commandExecution/outputDelta" => {
            if let (Some(id), Some(piece)) = (params["itemId"].as_str(), params["delta"].as_str()) {
                state.running.append(id, piece);
            }
        }
        "item/completed" => {
            let item = &params["item"];
            match item["type"].as_str() {
                Some("agentMessage") => {
                    live.partial.clear();
                    if let Some(text) = item["text"].as_str().filter(|t| !t.trim().is_empty()) {
                        state.last_message = Some(text.to_owned());
                        events.push(EventKind::Message { text: text.to_owned() });
                    }
                }
                Some("reasoning") => {
                    if item["id"] == live.thinking.item.as_str() {
                        live.thinking = Thinking::default();
                    }
                    let summary = item["summary"]
                        .as_array()
                        .map(|a| a.iter().filter_map(|s| s.as_str()).collect::<Vec<_>>().join("\n"))
                        .unwrap_or_default();
                    push_text(&mut events, Some(&summary), true);
                }
                // O item só diz que aconteceu; o tamanho novo vem no próximo `tokenUsage`.
                Some("contextCompaction") => {
                    events.push(EventKind::Compacted { trigger: None, before: None, after: None, duration_ms: None });
                }
                _ => {
                    events = item_completed(item, state).unwrap_or_default();
                    state.running.end(item["id"].as_str().unwrap_or_default());
                    if let Some(at) = live.commands.iter().position(|c| item["id"] == c.item.as_str()) {
                        // Um comando que passou do turno acabou: a lista do segundo plano muda.
                        if live.commands.remove(at).background {
                            frame = Some(claude::session::Frame::BackgroundTasks(live.background()));
                        }
                    }
                }
            }
        }
        "turn/completed" => {
            let turn = &params["turn"];
            let status = turn["status"].as_str().unwrap_or("completed");
            let is_error = status != "completed";
            let stop = match status {
                "completed" => None,
                "interrupted" => Some(StopReason::Aborted),
                _ => Some(StopReason::Error),
            };
            let error = turn["error"]["message"].as_str().map(str::to_owned);
            // Sai em todo fim de turno, usada ou não: o estado segue para o próximo.
            let said = state.last_message.take();
            let duration_ms = turn["durationMs"].as_u64();
            live.turn_id = None;
            live.partial.clear();
            events.push(EventKind::Result {
                text: error.filter(|_| is_error).or(said),
                is_error,
                cost_usd: None,
                duration_ms,
                tokens: live.total,
                model: live.model.clone(),
                stop,
                by_model: Vec::new(),
                // O total é o da sessão, como no modo por turno.
                cumulative: Cumulative { cost: false, tokens: live.total.take().is_some() },
            });
            // O que ainda roda passou do turno.
            live.commands.iter_mut().for_each(|c| c.background = true);
            frame = Some(claude::session::Frame::TurnEnded(claude::session::TurnEnd {
                background: Some(live.background()),
                ..Default::default()
            }));
        }
        _ => {}
    }
    claude::session::Line { events, frame }
}

#[cfg(test)]
mod live_line_tests {
    use super::*;
    use crate::adapters::claude::session::{Frame, Line};

    fn reader() -> (ParseState, CodexLiveState) {
        (ParseState::default(), CodexLiveState { thread_id: Some("t".into()), ..Default::default() })
    }

    #[test]
    fn raciocinio_aparece_enquanto_e_escrito_sem_cobrir_a_resposta() {
        let (mut state, mut live) = reader();
        let mut read = |method: &str, params: Value| {
            let mut params = params;
            params["threadId"] = json!("t");
            read_live_line(&json!({ "method": method, "params": params }).to_string(), &mut state, &mut live).events
        };
        let think = |part: u64, delta: &str| json!({ "itemId": "r1", "summaryIndex": part, "delta": delta });
        let partial = |thinking, text: &str| vec![EventKind::Partial { thinking, text: text.into() }];
        let delta = "item/reasoning/summaryTextDelta";
        assert_eq!(read(delta, think(0, "Vou ")), partial(true, "Vou "));
        assert_eq!(read(delta, think(0, "ler")), partial(true, "Vou ler"));
        assert_eq!(read(delta, think(1, "Achei")), partial(true, "Vou ler\nAchei"));
        // A resposta começou antes de o resumo acabar.
        assert_eq!(read("item/agentMessage/delta", json!({ "delta": "pron" })), partial(false, "pron"));
        assert_eq!(read(delta, think(1, "!")), []);
        let done = json!({ "item": { "type": "reasoning", "id": "r1", "summary": ["Vou ler", "Achei!"] } });
        assert_eq!(read("item/completed", done), [EventKind::Thinking { text: "Vou ler\nAchei!".into() }]);
        assert_eq!(read("item/agentMessage/delta", json!({ "delta": "to" })), partial(false, "pronto"));
        read("item/completed", json!({ "item": { "type": "agentMessage", "id": "m1", "text": "pronto" } }));
        // Outro item começa do zero.
        assert_eq!(read(delta, json!({ "itemId": "r2", "summaryIndex": 0, "delta": "Agora" })), partial(true, "Agora"));
    }

    #[test]
    fn pergunta_vai_ao_usuario_e_a_resposta_volta_pelo_id_dela() {
        let (mut state, mut live) = reader();
        let ask = |id: u64, thread: &str, secret: bool| json!({ "id": id, "method": "item/tool/requestUserInput", "params": {
            "threadId": thread, "turnId": "u", "itemId": "call_1", "isBlocking": false,
            "questions": [
                { "id": "cor", "header": "Cor", "question": "Qual cor?", "isSecret": secret, "options": [{ "label": "Azul", "description": "a" }] },
                { "id": "tom", "header": "Tom", "question": "Qual tom?", "options": [{ "label": "Claro", "description": "c" }] },
            ],
        } }).to_string();
        let Line { events, frame: Some(Frame::Permission(request)) } = read_live_line(&ask(0, "t", false), &mut state, &mut live) else { panic!() };
        assert!(events.is_empty());
        // O id do Codex recomeça em cada processo: no log vai com a chamada.
        assert_eq!((request.request_id.as_str(), request.tool.as_str()), ("call_1-0", crate::model::QUESTION_TOOL));
        let mut input = request.input.clone();
        input["answers"] = json!({ "Qual cor?": "Azul", "Qual tom?": "bem escuro" });
        let sent = |line: String| serde_json::from_str::<Value>(&line).unwrap();
        let answer = sent(live_answer(&live, "call_1-0", &input));
        assert_eq!(answer["id"], json!(0));
        assert_eq!(answer["result"], json!({ "answers": { "cor": { "answers": ["Azul"] }, "tom": { "answers": ["user_note: bem escuro"] } } }));
        // Pular não põe palavras na boca do usuário; o que ele escreveu, sim.
        assert_eq!(sent(live_skip(&live, &request, None))["result"], json!({ "answers": {} }));
        assert_eq!(sent(live_skip(&live, &request, Some("tanto faz")))["result"]["answers"]["cor"], json!({ "answers": ["user_note: tanto faz"] }));
        // A de um subagent, a que pede segredo e qualquer outro pedido são recusados, com o id de cada um.
        for line in [ask(1, "sub", false), ask(1, "t", true), json!({ "id": 1, "method": "item/fileChange/requestApproval", "params": { "threadId": "t", "itemId": "call_1" } }).to_string()] {
            let Some(Frame::Unsupported { request_id, .. }) = read_live_line(&line, &mut state, &mut live).frame else { panic!("{line}") };
            let refusal = sent(live_refuse(&live, &request_id, "não"));
            assert_eq!((&refusal["id"], &refusal["error"]["message"]), (&json!(1), &json!("não")));
            live.requests.pop();
        }
        // O turno acabou com a pergunta aberta: a CLI a fecha.
        let resolved = read_live_line(r#"{"method":"serverRequest/resolved","params":{"threadId":"t","requestId":0}}"#, &mut state, &mut live);
        assert_eq!(resolved.frame, Some(Frame::RequestCancelled { request_id: "call_1-0".into() }));
        assert!(live.requests.is_empty());
    }

    #[test]
    fn resumo_escolhido_pelo_usuario_no_config_do_codex_vale() {
        let home = tempfile::tempdir().unwrap();
        let chooses = |text: &str| {
            std::fs::write(home.path().join("config.toml"), text).unwrap();
            chooses_summary(Some(home.path()))
        };
        assert!(!chooses("model = \"x\"\n"));
        assert!(chooses("model_reasoning_summary = \"none\"\n"));
        assert!(chooses("[profiles.a]\nmodel_reasoning_summary = \"detailed\"\n"));
        assert!(!chooses_summary(None));
    }
}

#[cfg(test)]
mod live_reconcile_tests {
    use super::*;

    #[test]
    fn trocar_autonomia_no_codex_vivo_reabre_o_processo() {
        let mut read_only: TaskSpec = serde_json::from_value(json!({
            "agent": "codex", "prompt": "p", "cwd": "/tmp", "autonomy": "read_only",
        }))
        .unwrap();
        let turn = Turn::first(&read_only);
        let ro_inv = live_invocation(&read_only, PathBuf::from("codex"), &turn);
        assert_eq!(live_reconcile(&ro_inv, &ro_inv), claude::session::Reconcile::Keep(Vec::new()));

        read_only.autonomy = Autonomy::Full;
        let full_inv = live_invocation(&read_only, PathBuf::from("codex"), &turn);
        assert_eq!(live_reconcile(&ro_inv, &full_inv), claude::session::Reconcile::Reopen);
        assert_eq!(live_reconcile(&full_inv, &ro_inv), claude::session::Reconcile::Reopen);
    }
}

