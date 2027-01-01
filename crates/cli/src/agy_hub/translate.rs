//! O que o hub do Antigravity conta (os `AgentStateUpdate` do `StreamAgentStateUpdates`) virando as linhas que a sessão
//! viva lê: o mesmo NDJSON do `stream-json` do `agy`, mais as linhas `{"event":"hub"}` do que ele não tem. Puro: sem
//! rede, sem processo e sem relógio.
//!
//! - **O turno acaba quando a conversa para:** o estado `IDLE` só fecha com `fullyIdle` ou com um comando em segundo plano
//!   na lista. `IDLE` sem os dois é o agent esperando um subagent, e o turno segue.
//! - **Mensagem mandada e ainda não lida segura o turno:** um `IDLE` que já estava no caminho não o fecha.
//! - **O que já estava na conversa não sai de novo:** os passos do primeiro estado recebido são a linha de base.
//! - **O uso vem do passo de cada resposta do modelo,** também as dos subagents, e sai por modelo no fim do turno.

use std::collections::{BTreeMap, HashMap, VecDeque};

use serde_json::{Value, json};

/// O servidor MCP do agent-vision, o único que uma tarefa só leitura chama.
const OWN_TOOLS: &str = "agent_vision/";
/// Maior saída de uma ferramenta sem formato conhecido, em caracteres.
const MAX_OUTPUT: usize = 20_000;

/// Uma mensagem mandada ao hub que ainda não apareceu na conversa.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Sent {
    Turn,
    Steer(String),
}

/// O que fazer com um estado lido.
#[derive(Debug, Clone, PartialEq)]
pub enum Act {
    /// Uma linha para o daemon.
    Line(Value),
    /// Acompanhar a conversa de um subagent.
    Follow(String),
    /// Responder um pedido do hub (`HandleCascadeUserInteraction`).
    Answer { conversation: String, interaction: Value },
    /// Uma tarefa só leitura escreveu ou rodou um comando: o bloqueio não valeu, e o processo não pode seguir.
    Breach(String),
    /// O turno não tem como seguir, com o motivo: ele para e falha, em vez de esperar para sempre.
    Stuck(String),
}

#[derive(Debug, Default)]
struct Conversation {
    /// A chamada que abriu o subagent; `None` na conversa da tarefa.
    parent: Option<String>,
    /// O estado mostrado de cada passo.
    shown: HashMap<u64, String>,
    /// O texto já mandado do passo de resposta em andamento.
    text: HashMap<u64, String>,
    /// O raciocínio já mandado do passo em andamento; `None`: já saiu inteiro.
    thinking: HashMap<u64, Option<String>>,
    /// O pedido já respondido ou entregue de cada passo que espera.
    asked: HashMap<u64, Value>,
    /// A falha do subagent, se nada veio depois dela.
    error: Option<String>,
    last_text: String,
    /// O recado do subagent ao pai (`send_message`): é a resposta dele.
    report: Option<String>,
    done: bool,
}

/// Uma chamada `invoke_subagent` à espera dos filhos.
#[derive(Debug)]
struct Spawn {
    line: Value,
    children: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Usage {
    input: u64,
    output: u64,
    thinking: u64,
    cached: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Background {
    id: String,
    kind: Option<String>,
    description: Option<String>,
}

pub struct Translator {
    id: String,
    read_only: bool,
    /// Há quem responda às perguntas do agent.
    ask: bool,
    /// O id do catálogo de cada modelo, pelo nome interno do hub.
    models: HashMap<String, String>,
    /// O último passo que já estava na conversa ao abrir.
    baseline: Option<u64>,
    conversations: HashMap<String, Conversation>,
    spawns: HashMap<String, Spawn>,
    sent: VecDeque<Sent>,
    running: bool,
    fully_idle: bool,
    open: bool,
    cancelled: bool,
    background: Vec<Background>,
    shown_background: Vec<Background>,
    /// O que acabou em segundo plano sem turno aberto, até se saber se o agent volta a falar.
    ended: Option<Background>,
    usage: BTreeMap<String, Usage>,
    window: Option<u64>,
    /// O que ocupava o contexto na última chamada ao modelo (`tokenBreakdown`).
    context: Option<Value>,
    error: Option<String>,
    /// Por que a ponte parou o turno por conta própria: ele falha, em vez de sair como cancelado.
    failed: Option<String>,
    questions: HashMap<String, Question>,
    /// Quantas perguntas já saíram: um passo pode fazer mais de uma.
    question_count: u64,
}

/// Uma pergunta do agent à espera do usuário.
#[derive(Debug, Clone)]
struct Question {
    trajectory: Value,
    step: u64,
    questions: Vec<Value>,
}

fn hub(kind: &str, mut rest: Value) -> Act {
    rest["type"] = json!(kind);
    Act::Line(json!({ "event": "hub", "hub": rest }))
}

/// O número de um campo de 64 bits, que o JSON do protobuf manda como texto.
fn number(v: &Value) -> u64 {
    v.as_u64().or_else(|| v.as_str()?.parse().ok()).unwrap_or(0)
}

fn text(v: &Value) -> Option<String> {
    v.as_str().filter(|s| !s.trim().is_empty()).map(str::to_owned)
}

fn short<'a>(v: &'a Value, prefix: &str) -> &'a str {
    let name = v.as_str().unwrap_or_default();
    name.strip_prefix(prefix).unwrap_or(name)
}

fn step_kind(step: &Value) -> &str {
    short(&step["type"], "CORTEX_STEP_TYPE_")
}

fn step_status(step: &Value) -> &str {
    short(&step["status"], "CORTEX_STEP_STATUS_")
}

fn error_text(error: &Value) -> String {
    ["shortError", "userErrorMessage", "modelErrorMessage", "fullError"]
        .iter()
        .find_map(|k| text(&error[*k]))
        .unwrap_or_else(|| "erro sem descrição".into())
}

/// Um comando ou uma escrita que passou do bloqueio do só leitura: concluído, encerrado depois de começar ou em segundo
/// plano. O que foi negado acaba em erro, sem código de saída.
fn broke_out(step: &Value, kind: &str, status: &str) -> bool {
    match kind {
        "RUN_COMMAND" => status == "DONE" || !step["runCommand"]["exitCode"].is_null() || step["taskDetails"].is_object(),
        "CODE_ACTION" => status == "DONE",
        _ => step["taskDetails"].is_object() && step["metadata"]["toolCall"]["name"] == "run_command",
    }
}

/// A saída de uma ferramenta, pelo formato do passo; num passo desconhecido, o que ele traz, cortado.
fn output(step: &Value) -> String {
    let known = [
        &step["runCommand"]["combinedOutput"]["full"],
        &step["viewFile"]["content"],
        &step["mcpTool"]["resultString"],
        &step["generic"]["result"]["result"],
    ];
    if let Some(found) = known.into_iter().find_map(Value::as_str) {
        return found.to_owned();
    }
    if let Some(questions) = step["askQuestion"]["questions"].as_array() {
        return questions.iter().map(answered).collect::<Vec<_>>().join("\n");
    }
    let edit = &step["codeAction"]["actionResult"]["edit"];
    if let Some(lines) = edit["diff"]["unifiedDiff"]["lines"].as_array() {
        let marked = lines.iter().map(|l| {
            let sign = match short(&l["type"], "UNIFIED_DIFF_LINE_TYPE_") {
                "INSERT" => '+',
                "DELETE" => '-',
                _ => ' ',
            };
            format!("{sign}{}", l["text"].as_str().unwrap_or_default())
        });
        return marked.collect::<Vec<_>>().join("\n");
    }
    let payload = step.as_object().into_iter().flatten().find(|(k, v)| v.is_object() && !matches!(k.as_str(), "metadata" | "taskDetails" | "error" | "requestedInteraction" | "customExtensions"));
    payload.map(|(_, v)| v.to_string().chars().take(MAX_OUTPUT).collect()).unwrap_or_default()
}

/// Uma pergunta respondida, numa linha.
fn answered(q: &Value) -> String {
    let picked = |id: &Value| q["options"].as_array().into_iter().flatten().find(|o| o["id"] == *id).and_then(|o| o["text"].as_str());
    let chosen: Vec<&str> = q["selectedOptionIds"].as_array().into_iter().flatten().filter_map(picked).chain(q["writeInResponse"].as_str().filter(|w| !w.is_empty())).collect();
    let answer = if chosen.is_empty() { "sem resposta".to_owned() } else { chosen.join(", ") };
    format!("{} {answer}", q["question"].as_str().unwrap_or_default())
}

impl Translator {
    pub fn new(id: String, read_only: bool, ask: bool, models: HashMap<String, String>) -> Self {
        Self {
            conversations: HashMap::from([(id.clone(), Conversation::default())]),
            id,
            read_only,
            ask,
            models,
            baseline: None,
            spawns: HashMap::new(),
            sent: VecDeque::new(),
            running: false,
            fully_idle: true,
            open: false,
            cancelled: false,
            background: Vec::new(),
            shown_background: Vec::new(),
            ended: None,
            usage: BTreeMap::new(),
            window: None,
            context: None,
            error: None,
            failed: None,
            questions: HashMap::new(),
            question_count: 0,
        }
    }

    /// O primeiro estado da conversa chegou: dá para mandar mensagem.
    pub fn ready(&self) -> bool {
        self.baseline.is_some()
    }

    /// A conversa está parada com uma mensagem que o hub aceitou e não leu. Vale também com o turno já fechado: a que cruza
    /// com o fim dele espera o hub abrir o seguinte.
    pub fn stalled(&self) -> bool {
        !self.running && self.fully_idle && !self.sent.is_empty()
    }

    /// Uma mensagem vai ao hub agora.
    pub fn sending(&mut self, message: Sent) {
        if message == Sent::Turn {
            self.begin();
        }
        self.sent.push_back(message);
    }

    fn begin(&mut self) {
        self.open = true;
        self.cancelled = false;
        self.error = None;
        self.failed = None;
    }

    /// O hub recusou a mensagem que [`Self::sending`] anunciou.
    pub fn refused(&mut self, message: &Sent, reason: &str) -> Vec<Act> {
        self.sent.retain(|s| s != message);
        if *message != Sent::Turn {
            return Vec::new();
        }
        self.error = Some(reason.to_owned());
        self.close()
    }

    /// O daemon mandou parar o turno.
    pub fn cancelling(&mut self) -> Vec<Act> {
        self.cancelled = true;
        self.sent.clear();
        let open: Vec<String> = self.questions.drain().map(|(id, _)| id).collect();
        open.into_iter().map(|id| hub("question_cancelled", json!({ "request_id": id }))).collect()
    }

    /// A ponte para o turno por conta própria. `false`: não há turno aberto para falhar.
    pub fn failing(&mut self, reason: &str) -> bool {
        if self.open {
            self.failed = Some(reason.to_owned());
        }
        self.open
    }

    /// Ninguém leu a mensagem no prazo. A de um turno o faz falhar; a do meio dele não chegou, e o usuário fica sabendo.
    pub fn give_up(&mut self) -> Vec<Act> {
        let turn = self.sent.contains(&Sent::Turn);
        self.sent.clear();
        let mut acts = Vec::new();
        if turn {
            self.error = Some("o Antigravity recebeu a mensagem e não a leu".into());
        } else {
            acts.push(hub("error", json!({ "message": "o Antigravity recebeu a mensagem enviada no meio do turno e não a leu; mande de novo" })));
        }
        if self.open {
            acts.extend(self.close());
        }
        acts.push(hub("settled", json!({})));
        acts
    }

    /// O subagent ainda trabalha, e a ponte precisa da conversa dele.
    pub fn follows(&self, child: &str) -> bool {
        self.conversations.get(child).is_some_and(|c| c.parent.is_some() && !c.done)
    }

    /// A resposta do usuário a uma pergunta: a interação para o hub. `response` é o que o daemon escreve (`allow` com as
    /// respostas por pergunta, ou `deny` com o motivo).
    pub fn answer(&mut self, request_id: &str, response: &Value) -> Option<Act> {
        let asked = self.questions.remove(request_id)?;
        let allowed = response["behavior"] == "allow";
        let answers = &response["updatedInput"]["answers"];
        let responses: Vec<Value> = asked
            .questions
            .iter()
            .map(|q| {
                let mut entry = q.clone();
                let picked = answers[q["question"].as_str().unwrap_or_default()].as_str().filter(|_| allowed);
                match picked {
                    Some(picked) => {
                        let options: Vec<&Value> = q["options"].as_array().into_iter().flatten().collect();
                        let id_of = |label: &str| options.iter().find(|o| o["text"] == label).map(|o| o["id"].clone());
                        // O app junta as escolhas de uma pergunta de várias com vírgula.
                        let ids = id_of(picked).map(|id| vec![id]).or_else(|| {
                            (q["isMultiSelect"] == true).then(|| picked.split(", ").map(id_of).collect::<Option<Vec<_>>>()).flatten()
                        });
                        match ids {
                            Some(ids) => entry["selectedOptionIds"] = json!(ids),
                            None => entry["writeInResponse"] = json!(picked),
                        }
                    }
                    None => match text(&response["message"]) {
                        Some(message) => entry["writeInResponse"] = json!(message),
                        None => entry["skipped"] = json!(true),
                    },
                }
                entry
            })
            .collect();
        Some(Act::Answer {
            conversation: self.id.clone(),
            interaction: json!({ "trajectoryId": asked.trajectory, "stepIndex": asked.step, "askQuestion": { "responses": responses } }),
        })
    }

    /// Lê um `AgentStateUpdate` da conversa `conversation`.
    pub fn update(&mut self, conversation: &str, u: &Value) -> Vec<Act> {
        let main = conversation == self.id;
        let steps = &u["mainTrajectoryUpdate"]["stepsUpdate"];
        let mut acts = Vec::new();
        if main && self.baseline.is_none() {
            let last = steps["indices"].as_array().into_iter().flatten().map(number).max();
            let total = number(&steps["totalLength"]);
            // Conversa vazia: nenhum passo é antigo. O índice começa em 0, então a linha de base é o próximo.
            self.baseline = Some(last.map_or(0, |l| l + 1).max(total));
            self.state(u, &mut acts);
            self.window(u, &mut acts);
            return acts;
        }
        let status = main && u["status"].is_string();
        let running = status && u["status"] != "CASCADE_RUN_STATUS_IDLE";
        // O começo de um turno vem antes dos passos dele, e o fim, depois.
        if running {
            self.state(u, &mut acts);
        }
        if main {
            self.window(u, &mut acts);
            self.background_list(u, &mut acts);
        }
        let indices = steps["indices"].as_array().into_iter().flatten().map(number);
        for (index, step) in indices.zip(steps["steps"].as_array().into_iter().flatten()) {
            if !main || self.baseline.is_some_and(|b| index >= b) {
                self.step(conversation, index, step, &mut acts);
            }
        }
        if main && !running {
            self.state(u, &mut acts);
        }
        if !main && u["status"] == "CASCADE_RUN_STATUS_IDLE" && u["fullyIdle"] == true {
            self.child_done(conversation, &mut acts);
        }
        acts
    }

    fn state(&mut self, u: &Value, acts: &mut Vec<Act>) {
        if let Some(status) = u["status"].as_str() {
            self.running = status != "CASCADE_RUN_STATUS_IDLE";
            self.fully_idle = u["fullyIdle"] == true;
        } else if u["fullyIdle"] == true {
            self.fully_idle = true;
        }
        if self.running {
            if !self.open {
                // O agent voltou a falar sozinho: um comando em segundo plano acabou.
                if let Some(ended) = self.ended.take() {
                    acts.push(notification(&ended, "completed"));
                    self.show_background(acts);
                }
                self.begin();
                acts.push(hub("turn_started", json!({})));
            }
            return;
        }
        if let Some(ended) = self.ended.take_if(|_| self.fully_idle) {
            // Ninguém volta a falar: o comando foi parado.
            acts.push(notification(&ended, "stopped"));
            self.show_background(acts);
        }
        let quiet = self.fully_idle || (!self.background.is_empty() && !self.cancelled);
        if self.open && quiet && self.sent.is_empty() {
            acts.extend(self.close());
        } else if !self.open && self.fully_idle {
            // Cancelado esperando o segundo plano: nenhum subagent segue trabalhando.
            self.end_spawns(acts);
        }
    }

    /// O que ocupa o contexto da conversa, como o hub o divide. Vazio até a primeira chamada ao modelo e depois de uma
    /// compactação.
    pub fn context(&self) -> Value {
        self.context.clone().unwrap_or_else(|| json!({}))
    }

    /// O tamanho da janela do modelo, quando muda, e a composição do contexto.
    fn window(&mut self, u: &Value, acts: &mut Vec<Act>) {
        let list = u["mainTrajectoryUpdate"]["generatorMetadatasUpdate"]["generatorMetadatas"].as_array();
        let about = |g: &Value| g["chatModel"]["chatStartMetadata"]["contextWindowMetadata"].clone();
        let window = list.into_iter().flatten().rev().find_map(|g| Some(number(&about(g)["maxContextTokens"])).filter(|n| *n > 0));
        // O hub repete as chamadas antigas sem a divisão (1.6.7): vale a última que a traz.
        let context = list.into_iter().flatten().rev().map(|g| about(g)["tokenBreakdown"].take()).find(|b| b["groups"].is_array());
        self.context = context.or(self.context.take());
        if window.is_some() && window != self.window {
            self.window = window;
            acts.push(hub("window", json!({ "tokens": window })));
        }
    }

    fn background_list(&mut self, u: &Value, acts: &mut Vec<Act>) {
        let update = &u["backgroundTasksUpdate"];
        if !update.is_object() {
            return;
        }
        let list: Vec<Background> = update["backgroundTasks"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|t| {
                let t = &t["taskSnapshot"];
                Some(Background { id: text(&t["taskId"])?, kind: text(&t["toolName"]), description: text(&t["description"]) })
            })
            .collect();
        if self.read_only && let Some(command) = list.iter().find(|b| b.kind.as_deref() == Some("run_command")) {
            acts.push(Act::Breach(command.kind.clone().unwrap_or_default()));
            return;
        }
        let gone = self.background.iter().find(|b| !list.contains(b)).cloned();
        self.background = list;
        // Sem turno aberto, a lista que esvazia espera: o agent volta a falar, ou o comando foi parado.
        if self.background.is_empty() && !self.open && gone.is_some() {
            self.ended = gone;
        } else {
            self.show_background(acts);
        }
    }

    fn show_background(&mut self, acts: &mut Vec<Act>) {
        if self.shown_background != self.background {
            self.shown_background = self.background.clone();
            let tasks: Vec<Value> = self.background.iter().map(|b| json!({ "task_id": b.id, "task_type": b.kind, "description": b.description })).collect();
            acts.push(hub("background", json!({ "tasks": tasks })));
        }
    }

    fn step(&mut self, conversation: &str, index: u64, step: &Value, acts: &mut Vec<Act>) {
        let (kind, status) = (step_kind(step), step_status(step));
        let main = conversation == self.id;
        if self.read_only && broke_out(step, kind, status) {
            acts.push(Act::Breach(step["metadata"]["toolCall"]["name"].as_str().unwrap_or(kind).to_owned()));
            return;
        }
        if status == "WAITING" {
            self.asked(conversation, index, step, acts);
        } else {
            // O mesmo passo pode pedir outra coisa depois.
            self.conversation(conversation).asked.remove(&index);
        }
        match kind {
            "USER_INPUT" if main => {
                if self.conversation(conversation).shown.insert(index, status.to_owned()).is_none()
                    && let Some(Sent::Steer(uuid)) = self.sent.pop_front()
                {
                    acts.push(hub("steer_read", json!({ "uuid": uuid })));
                }
            }
            "PLANNER_RESPONSE" => self.response(conversation, index, step, status, acts),
            "CHECKPOINT" => self.compacted(conversation, index, step, status, acts),
            "ERROR_MESSAGE" => self.failure(conversation, index, step, acts),
            _ if step["metadata"]["toolCall"]["name"].is_string() => self.tool(conversation, index, step, kind, status, acts),
            _ => {}
        }
    }

    fn conversation(&mut self, id: &str) -> &mut Conversation {
        self.conversations.entry(id.to_owned()).or_default()
    }

    fn response(&mut self, conversation: &str, index: u64, step: &Value, status: &str, acts: &mut Vec<Act>) {
        let main = conversation == self.id;
        let full = step["plannerResponse"]["response"].as_str().unwrap_or_default().to_owned();
        let state = self.conversation(conversation);
        if state.shown.get(&index).is_some_and(|s| s == "DONE") {
            return;
        }
        let before = state.text.insert(index, full.clone()).unwrap_or_default();
        let done = matches!(status, "DONE" | "CANCELED" | "ERROR");
        if done {
            state.shown.insert(index, "DONE".into());
            state.text.remove(&index);
            if !full.trim().is_empty() {
                state.last_text.clone_from(&full);
            }
            if status == "DONE" {
                state.error = None;
            }
        }
        let used = &step["metadata"]["modelUsage"];
        if done {
            self.spend(used);
        }
        if !main {
            return;
        }
        if done && status == "DONE" {
            // O modelo respondeu: a falha de antes foi superada.
            self.error = None;
        }
        self.thought(index, step, done || !full.is_empty(), acts);
        let mut line = json!({ "step_index": index, "step_type": "agent_response", "state": if done { "DONE" } else { "ACTIVE" } });
        if done {
            line["text"] = json!(full);
            if used.is_object() {
                line["usage"] = usage_json(&Usage {
                    input: number(&used["inputTokens"]),
                    output: number(&used["outputTokens"]),
                    thinking: number(&used["thinkingOutputTokens"]),
                    cached: number(&used["cacheReadTokens"]),
                });
            }
        } else {
            match full.strip_prefix(before.as_str()) {
                Some("") | None => return,
                Some(delta) => line["text_delta"] = json!(delta),
            }
        }
        acts.push(self.step_line(line));
    }

    /// O raciocínio do passo, que o hub manda inteiro a cada estado (`plannerResponse.thinking`, conferido com o 1.6.4). Ele
    /// acaba quando a resposta começa ou o passo fecha (`over`), e sai antes dela.
    fn thought(&mut self, index: u64, step: &Value, over: bool, acts: &mut Vec<Act>) {
        let Some(full) = text(&step["plannerResponse"]["thinking"]) else { return };
        let id = self.id.clone();
        let shown = self.conversation(&id).thinking.entry(index).or_insert_with(|| Some(String::new()));
        let Some(before) = shown else { return };
        let mut line = json!({ "step_index": index, "step_type": "agent_thinking", "state": if over { "DONE" } else { "ACTIVE" } });
        if over {
            line["text"] = json!(full);
            *shown = None;
        } else {
            let delta = full.strip_prefix(before.as_str()).filter(|d| !d.is_empty()).map(str::to_owned);
            *before = full;
            let Some(delta) = delta else { return };
            line["text_delta"] = json!(delta);
        }
        acts.push(self.step_line(line));
    }

    /// Soma ao turno o uso de uma chamada ao modelo.
    fn spend(&mut self, used: &Value) {
        if !used.is_object() {
            return;
        }
        let internal = used["model"].as_str().unwrap_or_default();
        let model = self.models.get(internal).cloned().unwrap_or_default();
        let sum = self.usage.entry(model).or_default();
        sum.input += number(&used["inputTokens"]);
        sum.output += number(&used["outputTokens"]);
        sum.thinking += number(&used["thinkingOutputTokens"]);
        sum.cached += number(&used["cacheReadTokens"]);
    }

    /// A CLI resumiu a conversa. O resumo é uma chamada ao modelo, também a de um subagent; a linha é a do modo por turno.
    fn compacted(&mut self, conversation: &str, index: u64, step: &Value, status: &str, acts: &mut Vec<Act>) {
        if status != "DONE" || self.conversation(conversation).shown.insert(index, "DONE".into()).is_some() {
            return;
        }
        self.spend(&step["metadata"]["modelUsage"]);
        if conversation == self.id {
            self.context = None;
            acts.push(self.step_line(json!({ "step_index": index, "step_type": "checkpoint", "state": "DONE" })));
        }
    }

    /// Uma falha do modelo: com o hub tentando de novo, um aviso; senão, a causa do fim do turno.
    fn failure(&mut self, conversation: &str, index: u64, step: &Value, acts: &mut Vec<Act>) {
        if self.conversation(conversation).shown.insert(index, "DONE".into()).is_some() {
            return;
        }
        let message = &step["errorMessage"];
        let message = if message.is_object() { message } else { step };
        let error = &message["error"];
        let reason = av_core::adapters::agy_failure(&error_text(error), None, error["errorCode"].as_u64(), None);
        if conversation != self.id {
            // Fica com o subagent: vira o resultado da chamada que o abriu, se ele não se recuperar.
            self.conversation(conversation).error = Some(reason);
            return;
        }
        if message["effect"].as_str().is_some_and(|e| e.starts_with("ERROR_EFFECT_RETRY")) {
            let attempt = reason.split_once("(attempt ").and_then(|(_, rest)| rest.split(')').next()?.parse::<u64>().ok());
            acts.push(hub("retry", json!({ "attempt": attempt, "reason": reason })));
        }
        self.error = Some(reason);
    }

    fn tool(&mut self, conversation: &str, index: u64, step: &Value, kind: &str, status: &str, acts: &mut Vec<Act>) {
        let main = conversation == self.id;
        let call = &step["metadata"]["toolCall"];
        let name = call["name"].as_str().unwrap_or("tool");
        // O recado do subagent ao pai é o resultado dele, que já aparece na chamada que o abriu.
        if !main && name == "send_message" {
            let arguments: Value = call["argumentsJson"].as_str().and_then(|a| serde_json::from_str(a).ok()).unwrap_or(Value::Null);
            if let Some(report) = text(&arguments["Message"]) {
                self.conversation(conversation).report = Some(report);
            }
            return;
        }
        let done = matches!(status, "DONE" | "ERROR" | "CANCELED");
        // Só depois de aberto o subagent tem conversa, e a linha dele precisa dizer qual é. Pelo nome da ferramenta: no
        // começo o hub ainda não dá ao passo o tipo próprio.
        if name == "invoke_subagent" && !done {
            return;
        }
        let call_id = if main { format!("step-{index}") } else { format!("{}-step-{index}", &conversation[..conversation.len().min(8)]) };
        let state = self.conversation(conversation);
        let parent = state.parent.clone();
        let first = !state.shown.contains_key(&index);
        if state.shown.insert(index, if done { "DONE" } else { "ACTIVE" }.into()).is_some_and(|s| s == "DONE" || !done) {
            return;
        }
        let parameters: Value = call["argumentsJson"].as_str().and_then(|a| serde_json::from_str(a).ok()).unwrap_or(json!({}));
        let mut line = json!({
            "step_index": index, "step_type": "tool", "state": if done { "DONE" } else { "ACTIVE" }, "tool_name": name,
            "call_id": call_id, "parent": parent, "first": first, "tool_info": { "name": name, "parameters": parameters },
        });
        if !done {
            acts.push(self.step_line(line));
            return;
        }
        let error = &step["error"];
        if status == "ERROR" || error.is_object() {
            line["state"] = json!("ERROR");
            line["tool_info"]["error"] = json!({ "message": error_text(error) });
        } else {
            line["tool_info"]["output"] = json!(output(step));
            if step["mcpTool"]["resultString"].is_null() && step["mcpTool"]["resultUri"].is_string() {
                line["tool_info"]["output_uri"] = step["mcpTool"]["resultUri"].clone();
            }
        }
        let children: Vec<String> = step["invokeSubagent"]["results"].as_array().into_iter().flatten().filter_map(|r| text(&r["conversationId"])).collect();
        if kind != "INVOKE_SUBAGENT" || children.is_empty() {
            acts.push(self.step_line(line));
            return;
        }
        // Quais conversas a chamada abriu: é por elas que o app liga a linha a cada subagent.
        if let Some(parameters) = line["tool_info"]["parameters"].as_object_mut() {
            parameters.insert("conversationIds".into(), json!(children));
        }
        // O hub dá a chamada por feita ao abrir o subagent; aqui ela acaba quando ele acaba, com a resposta dele.
        if first {
            let mut opening = line.clone();
            opening["state"] = json!("ACTIVE");
            acts.push(self.step_line(opening));
            line["first"] = json!(false);
        }
        for child in &children {
            self.conversations.insert(child.clone(), Conversation { parent: Some(call_id.clone()), ..Default::default() });
            acts.push(Act::Follow(child.clone()));
        }
        self.spawns.insert(call_id, Spawn { line, children });
    }

    /// Um subagent parou: a chamada que o abriu acaba quando todos os dela acabarem.
    fn child_done(&mut self, child: &str, acts: &mut Vec<Act>) {
        let state = self.conversation(child);
        // O primeiro estado de um subagent pode vir antes de ele começar.
        if state.shown.is_empty() {
            return;
        }
        state.done = true;
        let Some(call) = state.parent.clone() else { return };
        let all = self.spawns.get(&call).is_some_and(|s| s.children.iter().all(|c| self.conversations.get(c).is_some_and(|c| c.done)));
        if all {
            self.end_spawn(&call, acts);
        }
    }

    fn end_spawns(&mut self, acts: &mut Vec<Act>) {
        let calls: Vec<String> = self.spawns.keys().cloned().collect();
        for call in calls {
            self.end_spawn(&call, acts);
        }
    }

    fn end_spawn(&mut self, call: &str, acts: &mut Vec<Act>) {
        let Some(mut spawn) = self.spawns.remove(call) else { return };
        let (mut texts, mut errors) = (Vec::new(), Vec::new());
        for child in &spawn.children {
            let Some(child) = self.conversations.get_mut(child) else { continue };
            if let Some(error) = &child.error {
                errors.push(error.clone());
            } else if !child.done {
                errors.push("o subagent foi interrompido".to_owned());
            }
            child.done = true;
            let text = child.report.as_deref().unwrap_or(&child.last_text).trim();
            if !text.is_empty() {
                texts.push(text.to_owned());
            }
        }
        if errors.is_empty() {
            spawn.line["tool_info"]["output"] = json!(texts.join("\n\n"));
        } else {
            // O que os outros responderam vai junto do motivo.
            errors.extend(texts);
            spawn.line["state"] = json!("ERROR");
            spawn.line["tool_info"]["error"] = json!({ "message": errors.join("\n\n") });
        }
        acts.push(self.step_line(spawn.line));
    }

    /// O hub espera uma decisão. Permissão: tudo em `full`; em só leitura, só as ferramentas do agent-vision.
    fn asked(&mut self, conversation: &str, index: u64, step: &Value, acts: &mut Vec<Act>) {
        let wanted = &step["requestedInteraction"];
        if self.conversation(conversation).asked.insert(index, wanted.clone()).is_some_and(|before| before == *wanted) {
            return;
        }
        let trajectory = step["metadata"]["sourceTrajectoryStepInfo"]["trajectoryId"].clone();
        let mut interaction = json!({ "trajectoryId": trajectory, "stepIndex": index });
        if let Some(questions) = wanted["askQuestion"]["questions"].as_array() {
            if self.ask && conversation == self.id && !self.cancelled {
                self.question_count += 1;
                let id = format!("agy-{index}-{}", self.question_count);
                let input: Vec<Value> = questions
                    .iter()
                    .map(|q| {
                        let options: Vec<Value> = q["options"].as_array().into_iter().flatten().map(|o| json!({ "label": o["text"], "description": "" })).collect();
                        json!({ "question": q["question"], "header": "", "options": options, "multiSelect": q["isMultiSelect"] == true })
                    })
                    .collect();
                self.questions.insert(id.clone(), Question { trajectory, step: index, questions: questions.clone() });
                acts.push(hub("question", json!({ "request_id": id, "call_id": format!("step-{index}"), "input": { "questions": input } })));
                return;
            }
            interaction["askQuestion"] = json!({ "cancelled": true });
        } else if wanted["permission"].is_object() {
            let resource = &wanted["permission"]["resource"];
            let own = resource["action"] == "mcp" && resource["target"].as_str().is_some_and(|t| t.starts_with(OWN_TOOLS));
            interaction["permission"] = json!({ "allow": !self.read_only || own, "scope": "PERMISSION_SCOPE_ONCE" });
        } else if wanted["filePermission"].is_object() {
            interaction["filePermission"] = json!({
                "allow": !self.read_only, "scope": "PERMISSION_SCOPE_ONCE", "absolutePathUri": wanted["filePermission"]["absolutePathUri"],
            });
        } else if wanted["runCommand"].is_object() {
            interaction["runCommand"] = json!({ "confirm": !self.read_only, "submittedCommandLine": step["runCommand"]["commandLine"] });
        } else {
            let kind = wanted.as_object().and_then(|o| o.keys().next().cloned()).unwrap_or_else(|| step_kind(step).to_owned());
            acts.push(Act::Stuck(format!("o Antigravity pediu uma decisão que o agent-vision não atende ({kind})")));
            return;
        }
        acts.push(Act::Answer { conversation: conversation.to_owned(), interaction });
    }

    /// Fecha o turno: o que ficou em segundo plano e o `result`.
    fn close(&mut self) -> Vec<Act> {
        let mut acts = Vec::new();
        self.open = false;
        // Com um comando em segundo plano, um subagent pode seguir; nos outros fins ninguém mais trabalha.
        if self.background.is_empty() || self.cancelled {
            self.end_spawns(&mut acts);
        }
        self.show_background(&mut acts);
        // A falha que fez a ponte parar o turno vale mais que o cancelamento que ela mesma pediu.
        let failed = self.failed.take();
        let cancelled = self.cancelled && failed.is_none();
        let error = failed.or(self.error.take());
        let status = if cancelled { "CANCELLED" } else if error.is_some() { "ERROR" } else { "SUCCESS" };
        let id = self.id.clone();
        let response = std::mem::take(&mut self.conversation(&id).last_text);
        let usage: serde_json::Map<String, Value> = std::mem::take(&mut self.usage).into_iter().map(|(model, u)| (model, usage_json(&u))).collect();
        acts.push(Act::Line(json!({ "event": "result", "result": {
            "conversation_id": self.id, "status": status, "response": response,
            "error": error.map(|message| json!({ "message": message })), "usage_by_model": usage,
        } })));
        acts
    }

    fn step_line(&self, mut line: Value) -> Act {
        line["conversation_id"] = json!(self.id);
        Act::Line(json!({ "event": "step_update", "step_update": line }))
    }
}

fn usage_json(u: &Usage) -> Value {
    json!({ "input_tokens": u.input, "output_tokens": u.output, "thinking_tokens": u.thinking, "cache_read_tokens": u.cached })
}

fn notification(task: &Background, status: &str) -> Act {
    hub("task_ended", json!({ "task_id": task.id, "status": status, "summary": task.description }))
}
