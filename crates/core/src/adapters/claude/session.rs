//! Sessão viva do Claude Code (ADR 0028): um processo `claude -p --input-format stream-json` por tarefa, que recebe
//! mensagens e controles pelo stdin e escreve no mesmo `stream-json` do modo por turno.
//!
//! # Regras
//!
//! - **Só o protocolo, puro.** Aqui se monta o que o host escreve e se lê o que a CLI manda além do log da
//!   conversa. Processo, stdin, prazos e travas são do `Manager`.
//! - **Uma linha, um parse.** [`read_line`] devolve os eventos de sempre (o parser do modo por turno) e, se a linha
//!   for do protocolo, o [`Frame`]. Um quadro não vira evento de log aqui: o que vai para o log é do `Manager`.
//! - **Nenhuma resposta de permissão grava configuração.** As sugestões da CLI passam por [`safe_suggestions`] antes
//!   de chegar a alguém: destino `session` sempre, e `setMode` só para `default` ou `acceptEdits`.
//! - **Pedido que o host não sabe atender é recusado na hora** ([`refuse`]): `can_use_tool` malformado vira `deny`,
//!   outro `control_request` vira erro. Pedido cancelado pela CLI ([`Frame::RequestCancelled`]) não tem resposta.
//! - As linhas montadas aqui vão sem o `\n`: quem escreve no stdin põe uma por linha, e nunca duas mensagens sem um
//!   `result` entre elas, fora as que entram no meio do turno (ADRs 0030 e 0073).
//! - Formatos conferidos com a CLI real (2.1.334); as linhas estão em `fixtures/claude_live_*.jsonl`.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::adapters::live::SlashCommand;
use crate::adapters::{CODE_MODE_ENV, Invocation, MCP_TOKEN_ENV, ParseState, Turn, parse_value};
use crate::model::{AgentKind, EventKind, TaskSpec};

/// Liga `system/session_state_changed` (`idle`, `running`, `requires_action`), que a CLI só emite com ela.
pub const STATE_EVENTS_ENV: &str = "CLAUDE_CODE_EMIT_SESSION_STATE_EVENTS";

/// A CLI guarda os arquivos que as ferramentas dela mudam, para poder voltá-los (`rewind_files`, ADR 0059).
pub const CHECKPOINT_ENV: &str = "CLAUDE_CODE_ENABLE_SDK_FILE_CHECKPOINTING";

/// Destino das permissões que o host devolve: só a sessão do processo, nada em `.claude/settings*.json`.
const SESSION: &str = "session";

/// A flag que manda os pedidos de permissão ao host (`can_use_tool`, com o valor `stdio`). Só a sessão viva de uma
/// tarefa com alguém para responder às perguntas do agent a recebe (ADR 0030).
pub const PROMPT_TOOL_FLAG: &str = "--permission-prompt-tool";

// ------------------------------------------------------------------------------------------------- abertura

/// O processo da sessão viva: os argumentos do modo por turno (mesma autonomia, MCP, modelo, persona e
/// anexos), mais `--input-format stream-json --replay-user-messages`, com o stdin vazio e aberto. O prompt do
/// turno vai depois, por [`turn_message`].
///
/// `attachments`, a pasta de anexos da tarefa, vai liberada mesmo sem anexo: a CLI não libera outra pasta depois de aberta,
/// e uma imagem mandada com um comando em segundo plano teria de esperar o fim do turno. Quem abre o processo cria a
/// pasta antes: no só leitura com `dontAsk`, a CLI nega a que não existia na abertura (conferido com a 2.1.358).
pub fn invocation(spec: &TaskSpec, program: PathBuf, turn: &Turn, attachments: &Path) -> Invocation {
    let mut inv = super::invocation_for(spec, program, turn, true);
    let dir = attachments.display().to_string();
    if !turn.attachment_dirs().contains(&dir) {
        inv.args.extend(["--add-dir".into(), dir]);
    }
    inv
}

/// `--settings` da sessão viva: o Code Mode, como no modo por turno, e `idleCompaction: false`, para a CLI não
/// chamar o modelo sozinha para compactar uma conversa parada.
pub(super) fn settings(code_mode: bool) -> String {
    json!({ "env": { CODE_MODE_ENV: if code_mode { "1" } else { "0" } }, "idleCompaction": false }).to_string()
}

/// O que fazer quando o próximo turno pede uma invocação diferente da que abriu o processo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reconcile {
    /// O processo serve: escreva estes controles (talvez nenhum) antes da mensagem.
    Keep(Vec<Control>),
    /// Feche o processo; o turno abre outro com `--resume`.
    Reopen,
}

/// Argumentos que mudam por controle, sem reabrir.
const BY_CONTROL: [&str; 3] = ["--permission-mode", "--model", "--effort"];

/// Os níveis que o [`Control::SetEffort`] aceita. Outro valor a CLI ignoraria sem dizer.
const EFFORTS: [&str; 5] = ["low", "medium", "high", "xhigh", "max"];

/// Compara a invocação que abriu o processo com a que o próximo turno pediria ([`invocation`] montada de novo).
/// Modo de permissão e modelo mudam por controle; o resto (autonomia que troca flags, MCP, esforço, persona,
/// Code Mode, conta) reabre. A pasta de um anexo que o processo não liberou também reabre: a CLI não tem controle
/// para acrescentar pasta (só `addDirectories` na resposta a uma permissão). O token do MCP não conta: ele vive
/// com o processo.
pub fn reconcile(open: &Invocation, next: &Invocation) -> Reconcile {
    let (mut a, b) = (Args::of(&open.args), Args::of(&next.args));
    // Aberto para o Code Mode, mas a sessão que ele gravou não é: a CLI recusou o modo, e o processo já está sem ele.
    let (on, off) = (settings(true), settings(false));
    if b.rest.contains(&off.as_str()) {
        a.rest.iter_mut().filter(|arg| **arg == on).for_each(|arg| *arg = &off);
    }
    let env = |inv: &Invocation| -> Vec<(String, Option<String>)> {
        // O Code Mode já conta no `--settings`.
        let env = inv.env.iter().filter(|(k, _)| k != CODE_MODE_ENV);
        env.map(|(k, v)| (k.clone(), (k != MCP_TOKEN_ENV).then(|| v.clone()))).collect()
    };
    if open.program != next.program || a.rest != b.rest || env(open) != env(next) || !b.dirs.iter().all(|d| a.dirs.contains(d)) {
        return Reconcile::Reopen;
    }
    let mut controls = Vec::new();
    match (a.value("--permission-mode"), b.value("--permission-mode")) {
        (x, y) if x == y => {}
        (Some(_), Some(mode)) => controls.push(Control::SetPermissionMode(mode.to_owned())),
        _ => return Reconcile::Reopen,
    }
    match (a.value("--model"), b.value("--model")) {
        (x, y) if x == y => {}
        // Sem modelo é o padrão da conta, que o `set_model` não foi conferido a pedir.
        (_, Some(model)) => controls.push(Control::SetModel(model.to_owned())),
        _ => return Reconcile::Reopen,
    }
    match (a.value("--effort"), b.value("--effort")) {
        // Trocar de modelo pode levar o esforço ao padrão dele: o escolhido vai de novo.
        (x, y) if x == y && (y.is_none() || a.value("--model") == b.value("--model")) => {}
        (_, Some(effort)) if EFFORTS.contains(&effort) => controls.push(Control::SetEffort(effort.to_owned())),
        // Sem esforço é o padrão da configuração do usuário, que o controle não sabe devolver.
        _ => return Reconcile::Reopen,
    }
    Reconcile::Keep(controls)
}

/// A invocação que descreve o processo depois de `controls` aceitos: o modo de permissão e o modelo passam a ser
/// os novos. É contra ela, e não contra a da abertura, que o turno seguinte faz a [`reconcile`]: senão, depois de
/// trocar `haiku` por `sonnet`, um turno que volta a pedir `haiku` seria igual à abertura e o processo ficaria no
/// `sonnet`.
pub fn applied(current: &Invocation, controls: &[Control]) -> Invocation {
    let mut next = current.clone();
    for control in controls {
        let (flag, value) = match control {
            Control::SetPermissionMode(mode) => ("--permission-mode", mode),
            Control::SetModel(model) => ("--model", model),
            Control::SetEffort(effort) => ("--effort", effort),
            _ => continue,
        };
        match next.args.iter().position(|a| a == flag) {
            Some(i) if i + 1 < next.args.len() => next.args[i + 1] = value.clone(),
            _ => next.args.extend([flag.to_owned(), value.clone()]),
        }
    }
    next
}

/// Argumentos separados pelo que cada um pede na [`reconcile`].
struct Args<'a> {
    rest: Vec<&'a str>,
    values: Vec<(&'a str, &'a str)>,
    dirs: Vec<&'a str>,
}

impl<'a> Args<'a> {
    fn of(args: &'a [String]) -> Self {
        let mut out = Args { rest: Vec::new(), values: Vec::new(), dirs: Vec::new() };
        let mut it = args.iter().map(String::as_str);
        while let Some(arg) = it.next() {
            // A cópia já foi feita na abertura: o processo é o da sessão nova.
            if arg == super::FORK_FLAG {
                continue;
            }
            let valued = BY_CONTROL.contains(&arg) || arg == "--resume" || arg == "--add-dir";
            match valued.then(|| it.next()).flatten() {
                Some(dir) if arg == "--add-dir" => out.dirs.push(dir),
                Some(value) => out.values.push((arg, value)),
                None => out.rest.push(arg),
            }
        }
        out
    }

    fn value(&self, flag: &str) -> Option<&'a str> {
        self.values.iter().find(|(f, _)| *f == flag).map(|(_, v)| *v)
    }
}

// --------------------------------------------------------------------------------------- host → CLI

/// Mensagem do usuário com o `uuid` do host, que volta no `command_lifecycle` e no eco (`isReplay`). A origem
/// `human` faz a CLI contar a mensagem em `queued_turn_count`; sem ela a contagem fica em 0 mesmo com mensagem na
/// fila (conferido).
pub fn user_message(text: &str, uuid: &str) -> String {
    user_content(json!(text), uuid)
}

fn user_content(content: Value, uuid: &str) -> String {
    json!({
        "type": "user",
        "message": { "role": "user", "content": content },
        "uuid": uuid,
        "parent_tool_use_id": null,
        "session_id": "",
        "origin": { "kind": "human" },
    })
    .to_string()
}

/// Imagem anexada até este tamanho vai na mensagem como bloco `image` (ADR 0030): em base64 ela fica abaixo dos
/// 5 MB que a API aceita por imagem. A maior vai pelo caminho, e a ferramenta de leitura da CLI a reduz.
pub const INLINE_IMAGE_BYTES: u64 = 3_750_000;
/// O quanto de imagem uma mensagem leva em blocos, somadas: o eco da mensagem (`--replay-user-messages`) cabe na
/// linha que o daemon lê, e a conversa não cresce demais de uma vez. O que passa vai pelo caminho.
pub const INLINE_IMAGES_TOTAL: u64 = 12 << 20;

/// A mensagem de um turno: o prompt com os caminhos dos anexos no fim, como o modo por turno manda no stdin; as
/// imagens que cabem ([`INLINE_IMAGE_BYTES`], [`INLINE_IMAGES_TOTAL`]) vão como bloco `image` em base64, o modelo as
/// vê sem chamar ferramenta, e o caminho delas fica no texto para quem quiser usar o arquivo. Lê os anexos do
/// disco: chame fora do runtime. Um anexo que não dá para ler vai pelo caminho, como antes.
pub fn turn_message(turn: &Turn, uuid: &str) -> String {
    use base64::Engine;
    let mut budget = INLINE_IMAGES_TOTAL;
    let mut blocks = Vec::new();
    let mut inline = Vec::new();
    for a in &turn.attachments {
        let Some(bytes) = inline_image(a, budget) else { continue };
        budget -= bytes.len() as u64;
        let data = base64::engine::general_purpose::STANDARD.encode(&bytes);
        blocks.push(json!({ "type": "image", "source": { "type": "base64", "media_type": a.mime, "data": data } }));
        inline.push(a.path.as_str());
    }
    if blocks.is_empty() {
        return user_message(&turn.prompt_with_paths(false), uuid);
    }
    let mut text = turn.prompt_listing(|a| !inline.contains(&a.path.as_str()));
    let list: Vec<String> = inline.iter().map(|p| format!("- {p}")).collect();
    text.push_str(&format!("\n\nImagens anexadas (já estão nesta mensagem; o arquivo fica em):\n{}", list.join("\n")));
    let mut content = vec![json!({ "type": "text", "text": text })];
    content.extend(blocks);
    user_content(Value::Array(content), uuid)
}

/// Os bytes da imagem, se ela vai em bloco: tipo aceito e tamanho dentro dos dois limites.
fn inline_image(a: &crate::model::Attachment, budget: u64) -> Option<Vec<u8>> {
    // Os tipos que a API aceita em bloco; SVG e AVIF vão pelo caminho.
    if !a.is_model_image() {
        return None;
    }
    let size = std::fs::metadata(&a.path).ok()?.len();
    if size == 0 || size > INLINE_IMAGE_BYTES || size > budget {
        return None;
    }
    let bytes = std::fs::read(&a.path).ok()?;
    (bytes.len() as u64 == size).then_some(bytes)
}

/// Um controle do host. A CLI responde cada um com um `control_response` do mesmo `request_id`
/// ([`Frame::Response`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Control {
    /// Confere a CLI na abertura. A resposta lista comandos, modelos, conta e `capabilities`.
    Initialize,
    /// Para o turno: o `result` vem com `terminal_reason` `aborted_streaming` ou `aborted_tools`, a ferramenta em
    /// andamento morre e o pedido de permissão aberto é cancelado. A resposta traz `still_queued`.
    Interrupt,
    /// Entrega já a mensagem de usuário com este `uuid`, escrita no meio do turno (ADR 0030): ela entra no turno em
    /// andamento, que não é abortado (o comando em primeiro plano vai para o segundo plano), e o `result` lista as
    /// duas. A resposta traz `send_now: "delivering"`. Uma CLI que não conhece o campo só interrompe: a mensagem
    /// abre o turno seguinte.
    SendNow(String),
    /// Tira da fila da CLI a mensagem com este `uuid`, escrita no meio do turno, se o modelo ainda não a leu: o
    /// `command_lifecycle` dela fecha com `cancelled`. Já lida, nada muda. Vai antes do [`Control::Interrupt`]: interrompida, a
    /// CLI abre um turno com o que sobrou na fila.
    CancelMessage(String),
    /// `default`, `acceptEdits`, `plan`, `dontAsk`...: vale a partir da próxima ferramenta.
    SetPermissionMode(String),
    /// O modelo da próxima resposta. Relê a conversa sem cache na primeira.
    SetModel(String),
    /// O esforço de raciocínio, da próxima chamada ao modelo em diante, também no meio de um turno.
    SetEffort(String),
    /// Passa para o segundo plano o que segura o turno (comandos e subagents), como o Ctrl+B do terminal. Responde
    /// `success` também quando não havia nada a passar: confira antes o [`ParseState`] (`foreground`).
    Background,
    /// Encerra um comando em segundo plano pelo `task_id`. Responde `success` mesmo com um id que não existe:
    /// a confirmação é o `task_notification` com `status: stopped` e a lista de `background_tasks_changed`.
    StopTask(String),
    /// Fecha a sessão: a CLI responde e sai com código 0.
    EndSession,
}

impl Control {
    fn request(&self) -> Value {
        match self {
            Control::Initialize => json!({ "subtype": "initialize" }),
            Control::Interrupt => json!({ "subtype": "interrupt" }),
            Control::SendNow(uuid) => json!({ "subtype": "interrupt", "send_now": true, "message_uuid": uuid }),
            Control::CancelMessage(uuid) => json!({ "subtype": "cancel_async_message", "message_uuid": uuid }),
            Control::SetPermissionMode(mode) => json!({ "subtype": "set_permission_mode", "mode": mode }),
            Control::SetModel(model) => json!({ "subtype": "set_model", "model": model }),
            Control::SetEffort(effort) => json!({ "subtype": "apply_flag_settings", "settings": { "effortLevel": effort } }),
            Control::Background => json!({ "subtype": "background_tasks" }),
            Control::StopTask(task) => json!({ "subtype": "stop_task", "task_id": task }),
            Control::EndSession => json!({ "subtype": "end_session" }),
        }
    }
}

/// A linha de um controle. O `request_id` é do host e volta na resposta.
pub fn control(request_id: &str, control: &Control) -> String {
    json!({ "type": "control_request", "request_id": request_id, "request": control.request() }).to_string()
}

/// Libera a ferramenta de um [`PermissionRequest`]. `input` é o que vai rodar (o do pedido, ou editado); `updates`
/// são as permissões que valem dali em diante, sempre só na sessão.
pub fn allow(request_id: &str, input: &Value, updates: &[PermissionUpdate]) -> String {
    let mut response = json!({ "behavior": "allow", "updatedInput": input });
    if !updates.is_empty() {
        response["updatedPermissions"] = updates.iter().map(PermissionUpdate::to_cli).collect();
    }
    success(request_id, response)
}

/// Nega a ferramenta: o modelo recebe `message` como erro da chamada e segue o turno.
pub fn deny(request_id: &str, message: &str) -> String {
    success(request_id, json!({ "behavior": "deny", "message": message }))
}

/// Recusa um pedido da CLI que o host não atende ([`Frame::Unsupported`]): `deny` para `can_use_tool`, erro para o
/// resto.
pub fn refuse(request_id: &str, subtype: &str, message: &str) -> String {
    if subtype == "can_use_tool" {
        return deny(request_id, message);
    }
    json!({ "type": "control_response", "response": { "subtype": "error", "request_id": request_id, "error": message } })
        .to_string()
}

fn success(request_id: &str, response: Value) -> String {
    json!({ "type": "control_response", "response": { "subtype": "success", "request_id": request_id, "response": response } })
        .to_string()
}

// ------------------------------------------------------------------------------------------- permissões

/// Uma permissão que o host pode oferecer ao usuário e devolver à CLI. Só existe com destino `session` (posto
/// por [`PermissionUpdate::to_cli`]); os tipos que a CLI aceita e ficam de fora daqui (`replaceRules`,
/// `removeRules`, `removeDirectories`) nunca chegam ao usuário.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum PermissionUpdate {
    /// Regras como `Bash(npm test)`, que a CLI passa a aplicar sem perguntar.
    AddRules { rules: Vec<PermissionRule>, behavior: RuleBehavior },
    /// Troca o modo de permissão da sessão.
    SetMode { mode: SessionMode },
    /// Libera pastas fora da de trabalho.
    AddDirectories { directories: Vec<String> },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PermissionRule {
    pub tool_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rule_content: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RuleBehavior {
    Allow,
    Deny,
    Ask,
}

/// Os modos que uma resposta de permissão pode ligar. `bypassPermissions`, `plan`, `auto` e `dontAsk` mudariam a
/// autonomia da tarefa e não são oferecidos.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SessionMode {
    Default,
    AcceptEdits,
}

impl PermissionUpdate {
    /// Como vai na resposta à CLI: com `destination: "session"`.
    pub fn to_cli(&self) -> Value {
        let mut v = serde_json::to_value(self).unwrap_or_default();
        v["destination"] = json!(SESSION);
        v
    }

    /// Como vai ao log e ao app ([`EventKind::PermissionRequest`]): sem destino, que na volta é sempre `session`.
    pub fn suggestion(&self) -> crate::model::PermissionSuggestion {
        use crate::model::{PermissionSuggestion as S, RuleBehavior as B, SuggestedMode as M, ToolRule};
        match self {
            PermissionUpdate::AddRules { rules, behavior } => S::AddRules {
                rules: rules.iter().map(|r| ToolRule { tool: r.tool_name.clone(), content: r.rule_content.clone() }).collect(),
                behavior: match behavior {
                    RuleBehavior::Allow => B::Allow,
                    RuleBehavior::Deny => B::Deny,
                    RuleBehavior::Ask => B::Ask,
                },
            },
            PermissionUpdate::SetMode { mode } => S::SetMode {
                mode: match mode {
                    SessionMode::Default => M::Default,
                    SessionMode::AcceptEdits => M::AcceptEdits,
                },
            },
            PermissionUpdate::AddDirectories { directories } => S::AddDirectories { directories: directories.clone() },
        }
    }

    fn valid(&self) -> bool {
        let filled = |s: &str| !s.trim().is_empty();
        match self {
            PermissionUpdate::AddRules { rules, .. } => !rules.is_empty() && rules.iter().all(|r| filled(&r.tool_name)),
            PermissionUpdate::SetMode { .. } => true,
            PermissionUpdate::AddDirectories { directories } => {
                !directories.is_empty() && directories.iter().all(|d| filled(d))
            }
        }
    }
}

/// As `permission_suggestions` de um `can_use_tool` que o host pode oferecer, na ordem: tipo conhecido, forma
/// válida e `setMode` só para `default` ou `acceptEdits`. O destino que a CLI sugeriu (`localSettings`,
/// `projectSettings`, `userSettings`) é descartado: na volta vai `session`.
pub fn safe_suggestions(suggestions: &Value) -> Vec<PermissionUpdate> {
    suggestions
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|s| serde_json::from_value::<PermissionUpdate>(s.clone()).ok())
        .filter(PermissionUpdate::valid)
        .collect()
}

// --------------------------------------------------------------------------------------- CLI → host

/// Uma linha da saída da sessão viva.
#[derive(Debug, Default, PartialEq)]
pub struct Line {
    /// Os eventos de log, os mesmos do modo por turno.
    pub events: Vec<EventKind>,
    /// O que a linha diz ao protocolo, se disser algo.
    pub frame: Option<Frame>,
}

/// Os comandos que a resposta do `initialize` lista: dela só eles saem, nunca a conta.
fn commands_of(v: &Value) -> Option<Vec<SlashCommand>> {
    let list = v["response"]["response"]["commands"].as_array().filter(|_| v["type"] == "control_response")?;
    let read = |c: &Value| {
        let command = SlashCommand::named(c["name"].as_str()?).described(&c["description"]);
        Some(SlashCommand { skill: c["builtin"] != true, ..command })
    };
    Some(list.iter().filter_map(read).collect())
}

/// Lê uma linha da saída: um parse do JSON para os eventos ([`parse_value`], que também conta o formato em
/// `state.tally`) e para o [`frame`]. Linha que não é JSON vira `EventKind::Raw`, como no modo por turno.
pub fn read_line(line: &str, state: &mut ParseState) -> Line {
    let line = line.trim();
    if line.is_empty() {
        return Line::default();
    }
    let Ok(v) = serde_json::from_str::<Value>(line) else {
        return Line { events: vec![EventKind::Raw { line: line.to_owned() }], frame: None };
    };
    track_foreground(&v, &mut state.foreground);
    state.running.claude_line(&v);
    if let Some(commands) = commands_of(&v) {
        state.commands = Some(commands);
    }
    let frame = frame(&v);
    if let Some(Frame::BackgroundTasks(tasks)) = &frame {
        state.running.keep_tasks(tasks);
    }
    Line { events: parse_value(AgentKind::ClaudeCode, &v, state), frame }
}

/// Mantém os comandos e subagents que seguram o turno. A CLI só registra um comando uns segundos depois de ele começar, e
/// antes disso o [`Control::Background`] não faz nada.
fn track_foreground(v: &Value, foreground: &mut std::collections::HashSet<String>) {
    if v["type"] == "result" {
        return foreground.clear();
    }
    let id = v["task_id"].as_str();
    match (v["subtype"].as_str(), id) {
        _ if v["type"] != "system" => {}
        (Some("task_started"), Some(id)) if v["is_backgrounded"] != true => {
            foreground.insert(id.to_owned());
        }
        (Some("task_notification"), Some(id)) => {
            foreground.remove(id);
        }
        (Some("task_updated"), Some(id)) if v["patch"]["is_backgrounded"] == true || v["patch"]["status"].is_string() => {
            foreground.remove(id);
        }
        (Some("background_tasks_changed"), _) => {
            for id in v["tasks"].as_array().into_iter().flatten().filter_map(|t| t["task_id"].as_str()) {
                foreground.remove(id);
            }
        }
        _ => {}
    }
}

/// O que uma linha da sessão viva diz ao protocolo, além do log.
#[derive(Debug, Clone, PartialEq)]
pub enum Frame {
    /// `system/init`: a CLI começou um turno, pedido pelo host ou aberto por ela. Um turno aberto por ela não tem
    /// `command_lifecycle` antes, e o `result` dele traz `origin` ([`TurnEnd::origin`]).
    TurnStarted { session_id: Option<String> },
    /// O eco de uma mensagem do host (`--replay-user-messages`), logo antes da primeira saída do modelo.
    Replay { uuid: String },
    /// O andamento de uma mensagem do host, pelo `uuid` dela.
    Lifecycle { uuid: String, state: Lifecycle },
    /// `can_use_tool`: a CLI espera a resposta ([`allow`] ou [`deny`]) para rodar a ferramenta.
    Permission(PermissionRequest),
    /// A CLI desistiu de um pedido dela (interrupção, ou um hook respondeu antes). Não responda.
    RequestCancelled { request_id: String },
    /// Um pedido da CLI que o host não atende, ou um `can_use_tool` sem ferramenta: responda com [`refuse`].
    Unsupported { request_id: String, subtype: String },
    /// Resposta a um [`Control`], ou o eco da resposta do host a um `can_use_tool` (mesmo `request_id` do pedido):
    /// quem não reconhece o id ignora.
    Response { request_id: String, outcome: Result<Value, ControlError> },
    /// Os comandos em segundo plano vivos agora (`background_tasks_changed`), a lista inteira. Vazia: nenhum.
    BackgroundTasks(Vec<BackgroundTask>),
    /// Uma tarefa da CLI acabou. Vale também para comando em primeiro plano interrompido (`status: stopped`): só é
    /// a origem de um turno quando o `task_id` estava em [`Frame::BackgroundTasks`].
    TaskNotification(TaskNotification),
    /// `session_state_changed` (com [`STATE_EVENTS_ENV`]). `Idle` sai depois de cada `result`, mesmo com comando em
    /// segundo plano vivo: não é o "CLI quieto".
    State(SessionState),
    /// `result`: o turno acabou. Os números e o texto saem no `EventKind::Result` da mesma linha.
    TurnEnded(TurnEnd),
    /// Nas CLIs que recebem a mensagem do meio do turno por um pedido próprio (`adapters::live::SendNow::Steer`): a
    /// resposta a ele. Recusada, o turno já tinha acabado (ou não aceita mensagem) e ela precisa abrir o seguinte.
    Steer { uuid: String, accepted: bool },
    /// A mensagem do meio do turno chegou ao modelo. Sem `uuid`, a CLI não diz qual: é a que esperava.
    SteerRead { uuid: Option<String> },
    /// A CLI não tem mais nada a fazer nem mensagem a ler (`session_settled` do Oh My Pi).
    Settled,
    /// `true`: o agent parou e só espera um comando em segundo plano, com o turno da CLI ainda aberto (Oh My Pi), e uma
    /// mensagem já pode ir. `false`: voltou a trabalhar.
    Resting(bool),
}

/// Estado de uma mensagem do host na fila da CLI (`command_lifecycle`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lifecycle {
    /// Recebida. Com um turno em andamento, espera ou entra nele.
    Queued,
    /// O turno dela começou: é a confirmação de entrega.
    Started,
    Completed,
    /// O turno dela foi interrompido.
    Cancelled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionState {
    Idle,
    Running,
    /// Esperando a resposta a um pedido de permissão.
    RequiresAction,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PermissionRequest {
    pub request_id: String,
    pub tool: String,
    pub input: Value,
    /// Já filtradas por [`safe_suggestions`]: o índice que o usuário escolher é desta lista.
    pub suggestions: Vec<PermissionUpdate>,
    /// A chamada da ferramenta no log (`ToolCall.id`).
    pub tool_use_id: Option<String>,
    /// O que a ferramenta vai fazer, nas palavras da CLI.
    pub description: Option<String>,
}

impl PermissionRequest {
    /// O pedido no log da tarefa, com as sugestões na ordem do índice que a resposta escolhe.
    pub fn event(&self) -> EventKind {
        EventKind::PermissionRequest {
            request_id: self.request_id.clone(),
            tool: self.tool.clone(),
            input: self.input.clone(),
            suggestions: self.suggestions.iter().map(PermissionUpdate::suggestion).collect(),
            tool_use_id: self.tool_use_id.clone(),
            description: self.description.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ControlError {
    pub message: String,
    /// `unsupported_request` para um controle que a CLI não conhece.
    pub code: Option<String>,
}

pub use crate::model::BackgroundTask;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskNotification {
    pub task_id: String,
    pub tool_use_id: Option<String>,
    /// `completed`, `stopped`, `failed`...
    pub status: String,
    pub summary: Option<String>,
}

/// O fim de um turno, no que importa à sessão.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TurnEnd {
    pub reason: Option<TerminalReason>,
    /// Mensagens `human` ainda na fila da CLI: mais de 0, outro turno vem sem o host escrever.
    pub queued_turns: Option<u64>,
    /// As mensagens do host que este turno atendeu; vazia num turno aberto pela CLI.
    pub messages: Vec<String>,
    /// Quem abriu o turno quando não foi uma mensagem: `task-notification` (um comando em segundo plano acabou).
    pub origin: Option<String>,
    /// Os comandos que o turno deixou rodando, na CLI que só os conta no fim dele (Codex). `None`: a CLI avisa à parte
    /// ([`Frame::BackgroundTasks`]).
    pub background: Option<Vec<BackgroundTask>>,
}

impl TurnEnd {
    /// A CLI ainda tem mensagem na fila para este processo.
    pub fn more_queued(&self) -> bool {
        self.queued_turns.unwrap_or(0) > 0
    }
}

/// Por que o turno acabou (`terminal_reason` do `result`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TerminalReason {
    Completed,
    /// Interrompido enquanto o modelo escrevia.
    AbortedStreaming,
    /// Interrompido com uma ferramenta rodando ou um pedido de permissão aberto.
    AbortedTools,
    MaxTurns,
    /// Os outros valores da CLI (`prompt_too_long`, `api_error`, `hook_stopped`...), como vieram.
    Other(String),
}

impl TerminalReason {
    /// O `terminal_reason` de uma linha `result`; `None` nas versões que não o mandam.
    pub fn of(result: &Value) -> Option<Self> {
        Some(match result["terminal_reason"].as_str()? {
            "completed" => TerminalReason::Completed,
            "aborted_streaming" => TerminalReason::AbortedStreaming,
            "aborted_tools" => TerminalReason::AbortedTools,
            "max_turns" => TerminalReason::MaxTurns,
            other => TerminalReason::Other(other.to_owned()),
        })
    }

    /// O turno parou por interrupção (`interrupt` ou SIGINT), não por erro.
    pub fn is_aborted(&self) -> bool {
        matches!(self, TerminalReason::AbortedStreaming | TerminalReason::AbortedTools)
    }
}

/// O quadro de protocolo de uma linha já lida como JSON; `None` para o que é só log.
pub fn frame(v: &Value) -> Option<Frame> {
    let text = |v: &Value| v.as_str().filter(|s| !s.is_empty()).map(String::from);
    match v["type"].as_str()? {
        "system" => match v["subtype"].as_str()? {
            "init" => Some(Frame::TurnStarted { session_id: text(&v["session_id"]) }),
            "background_tasks_changed" => Some(Frame::BackgroundTasks(
                v["tasks"]
                    .as_array()?
                    .iter()
                    .filter_map(|t| {
                        Some(BackgroundTask {
                            task_id: text(&t["task_id"])?,
                            kind: text(&t["task_type"]),
                            description: text(&t["description"]),
                        })
                    })
                    .collect(),
            )),
            "task_notification" => Some(Frame::TaskNotification(TaskNotification {
                task_id: text(&v["task_id"])?,
                tool_use_id: text(&v["tool_use_id"]),
                status: text(&v["status"])?,
                summary: text(&v["summary"]),
            })),
            "session_state_changed" => Some(Frame::State(match v["state"].as_str()? {
                "idle" => SessionState::Idle,
                "running" => SessionState::Running,
                "requires_action" => SessionState::RequiresAction,
                _ => return None,
            })),
            _ => None,
        },
        "user" if v["isReplay"] == true => Some(Frame::Replay { uuid: text(&v["uuid"])? }),
        "command_lifecycle" => Some(Frame::Lifecycle {
            uuid: text(&v["command_uuid"])?,
            state: match v["state"].as_str()? {
                "queued" => Lifecycle::Queued,
                "started" => Lifecycle::Started,
                "completed" => Lifecycle::Completed,
                "cancelled" => Lifecycle::Cancelled,
                _ => return None,
            },
        }),
        "control_request" => {
            // Sem id não há a quem responder.
            let request_id = text(&v["request_id"])?;
            let r = &v["request"];
            let subtype = r["subtype"].as_str().unwrap_or_default().to_owned();
            match text(&r["tool_name"]) {
                Some(tool) if subtype == "can_use_tool" && r["input"].is_object() => {
                    Some(Frame::Permission(PermissionRequest {
                        request_id,
                        tool,
                        input: r["input"].clone(),
                        suggestions: safe_suggestions(&r["permission_suggestions"]),
                        tool_use_id: text(&r["tool_use_id"]),
                        description: text(&r["description"]),
                    }))
                }
                _ => Some(Frame::Unsupported { request_id, subtype }),
            }
        }
        "control_cancel_request" => Some(Frame::RequestCancelled { request_id: text(&v["request_id"])? }),
        "control_response" => {
            let r = &v["response"];
            Some(Frame::Response {
                request_id: text(&r["request_id"])?,
                outcome: match r["subtype"].as_str() {
                    Some("success") => Ok(r["response"].clone()),
                    _ => Err(ControlError {
                        message: text(&r["error"]).unwrap_or_else(|| "a CLI recusou o controle".into()),
                        code: text(&r["error_code"]),
                    }),
                },
            })
        }
        "result" => Some(Frame::TurnEnded(TurnEnd {
            reason: TerminalReason::of(v),
            queued_turns: v["queued_turn_count"].as_u64(),
            messages: v["user_message_uuids"].as_array().into_iter().flatten().filter_map(text).collect(),
            origin: text(&v["origin"]["kind"]),
            background: None,
        })),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    //! Linhas reais do Claude Code 2.1.334 (Haiku), sem caminhos, ids nem conta.
    use super::*;
    use crate::adapters::adapter_tests::tests::spec;
    use crate::model::{Autonomy, StopReason};

    const CONTROLS: &str = include_str!("../fixtures/claude_live_controls.jsonl");
    const TURNS: &str = include_str!("../fixtures/claude_live_turns.jsonl");
    const BACKGROUND: &str = include_str!("../fixtures/claude_live_background.jsonl");
    const QUEUE: &str = include_str!("../fixtures/claude_live_queue.jsonl");
    /// Quatro turnos de uma sessão da 2.1.358: entra numa worktree, trabalha nela, sai e trabalha na pasta de origem.
    const WORKTREE: &str = include_str!("../fixtures/claude_worktree.jsonl");
    /// O que o host escreveu e a CLI aceitou.
    const HOST: &str = include_str!("../fixtures/claude_live_host.jsonl");

    fn read(jsonl: &str) -> (Vec<EventKind>, Vec<Frame>, ParseState) {
        let mut state = ParseState::default();
        let (mut events, mut frames) = (Vec::new(), Vec::new());
        for line in jsonl.lines() {
            let Line { events: e, frame } = read_line(line, &mut state);
            events.extend(e);
            frames.extend(frame);
        }
        (events, frames, state)
    }

    fn host(pick: impl Fn(&Value) -> bool) -> Value {
        HOST.lines().map(|l| serde_json::from_str::<Value>(l).unwrap()).find(|v| pick(v)).expect("linha do host")
    }

    fn json(line: &str) -> Value {
        serde_json::from_str(line).unwrap()
    }

    fn folders(jsonl: &str) -> Vec<(String, bool)> {
        read(jsonl).0.into_iter().filter_map(|e| match e {
            EventKind::AgentFolder { dir, moved } => Some((dir, moved)),
            _ => None,
        }).collect()
    }

    #[test]
    fn entrar_e_sair_de_uma_worktree_dizem_a_pasta_e_cada_turno_a_confirma() {
        let (home, away) = ("/projeto".to_owned(), "/projeto/.claude/worktrees/terceira".to_owned());
        assert_eq!(folders(WORKTREE), [
            (home.clone(), false), (away.clone(), true),
            (away.clone(), false),
            (away, false), (home.clone(), true),
            (home, false),
        ]);
    }

    /// O subagente em worktree própria não move a conversa, nem a chamada recusada ou a saída de outra ferramenta.
    #[test]
    fn so_a_troca_da_propria_conversa_move_o_agent() {
        let enter = WORKTREE.lines().skip(1).take(2).collect::<Vec<_>>().join("\n");
        assert_eq!(folders(&enter).len(), 1);
        assert!(folders(&enter.replace("\"parent_tool_use_id\":null", "\"parent_tool_use_id\":\"id-9\"")).is_empty());
        assert!(folders(&enter.replace("\"name\":\"EnterWorktree\"", "\"name\":\"Agent\"")).is_empty());
        let mut refused = json(enter.lines().nth(1).unwrap());
        refused["tool_use_result"] = json!("Error: Must not already be in a worktree");
        assert!(folders(&format!("{}\n{refused}", enter.lines().next().unwrap())).is_empty());
    }

    #[test]
    fn codificacao_bate_com_as_linhas_que_a_cli_aceitou() {
        let message = host(|v| v["origin"]["kind"] == "human");
        let text = message["message"]["content"].as_str().unwrap();
        assert_eq!(json(&user_message(text, message["uuid"].as_str().unwrap())), message);

        for c in [Control::Initialize, Control::Interrupt, Control::StopTask("bnnzk3rbh".into()), Control::EndSession] {
            let sent = host(|v| v["request"]["subtype"] == c.request()["subtype"] && v["request"]["task_id"] != "inexistente");
            assert_eq!(json(&control(sent["request_id"].as_str().unwrap(), &c)), sent, "{c:?}");
        }
        // A permissão aceita com a sugestão reescrita para a sessão: a ferramenta rodou e nada foi gravado.
        let accepted = host(|v| v["response"]["response"]["updatedPermissions"].is_array());
        let r = &accepted["response"];
        let rule = PermissionUpdate::AddRules {
            rules: vec![PermissionRule { tool_name: "Bash".into(), rule_content: Some("node -e \"setTimeout(()=>console.log('fim'),30000)\"".into()) }],
            behavior: RuleBehavior::Allow,
        };
        let line = allow(r["request_id"].as_str().unwrap(), &r["response"]["updatedInput"], &[rule]);
        assert_eq!(json(&line), accepted);
        // Sem permissões novas, o campo nem vai.
        let plain = host(|v| v["response"]["response"]["updatedInput"]["file_path"].is_string());
        let r = &plain["response"];
        assert_eq!(json(&allow(r["request_id"].as_str().unwrap(), &r["response"]["updatedInput"], &[])), plain);
    }

    #[test]
    fn controles_e_respostas_de_permissao_no_formato_do_sdk() {
        assert_eq!(json(&control("a", &Control::SetPermissionMode("acceptEdits".into())))["request"], serde_json::json!({"subtype": "set_permission_mode", "mode": "acceptEdits"}));
        assert_eq!(json(&control("b", &Control::SetModel("haiku".into())))["request"], serde_json::json!({"subtype": "set_model", "model": "haiku"}));
        assert_eq!(
            json(&deny("r1", "sem resposta do usuário")),
            serde_json::json!({"type": "control_response", "response": {"subtype": "success", "request_id": "r1", "response": {"behavior": "deny", "message": "sem resposta do usuário"}}})
        );
        assert_eq!(json(&refuse("r2", "can_use_tool", "não")), json(&deny("r2", "não")));
        assert_eq!(
            json(&refuse("r3", "hook_callback", "não atendido")),
            serde_json::json!({"type": "control_response", "response": {"subtype": "error", "request_id": "r3", "error": "não atendido"}})
        );
    }

    #[test]
    fn respostas_de_controle_trazem_o_payload_ou_o_erro() {
        let (_, frames, _) = read(CONTROLS);
        let outcome = |id: &str| frames.iter().find_map(|f| match f {
            Frame::Response { request_id, outcome } if request_id == id => Some(outcome.clone()),
            _ => None,
        }).unwrap();
        let init = outcome("id-1").unwrap();
        assert!(init["models"].as_array().is_some_and(|m| !m.is_empty()) && init["capabilities"].is_array(), "{init}");
        assert_eq!(outcome("id-2"), Err(ControlError { message: "Unsupported control request subtype: nao_existe".into(), code: Some("unsupported_request".into()) }));
        // `stop_task` com um id que não existe responde sucesso.
        assert_eq!(outcome("id-3"), Ok(serde_json::json!({})));
        // `end_session` responde sem payload.
        assert_eq!(outcome("id-4"), Ok(Value::Null));
    }

    #[test]
    fn turnos_interrompidos_e_pedido_de_permissao_cancelado() {
        let (events, frames, state) = read(TURNS);
        assert!(state.tally.unknown.is_empty(), "{:?}", state.tally.unknown);

        // Quatro mensagens: cada uma com fila, começo e fim, e o eco antes da resposta.
        let lifecycle: Vec<_> = frames.iter().filter_map(|f| match f { Frame::Lifecycle { state, .. } => Some(*state), _ => None }).collect();
        use Lifecycle::*;
        assert_eq!(lifecycle, [Queued, Started, Completed, Queued, Started, Cancelled, Queued, Started, Cancelled, Queued, Started, Cancelled]);
        assert_eq!(frames.iter().filter(|f| matches!(f, Frame::Replay { .. })).count(), 4);
        assert_eq!(frames.iter().filter(|f| matches!(f, Frame::TurnStarted { session_id: Some(_) })).count(), 4);

        let ends: Vec<_> = frames.iter().filter_map(|f| match f { Frame::TurnEnded(end) => Some(end.clone()), _ => None }).collect();
        let reasons: Vec<_> = ends.iter().map(|e| e.reason.clone().unwrap()).collect();
        assert_eq!(reasons, [TerminalReason::Completed, TerminalReason::AbortedStreaming, TerminalReason::AbortedTools, TerminalReason::AbortedTools]);
        assert!(ends.iter().all(|e| e.messages.len() == 1 && e.queued_turns == Some(0) && e.origin.is_none()));

        // O `result` interrompido vira parada por cancelamento, sem o diagnóstico interno como texto.
        let stops: Vec<_> = events.iter().filter_map(|e| match e { EventKind::Result { stop, text, is_error, .. } => Some((*stop, text.clone(), *is_error)), _ => None }).collect();
        assert_eq!(stops[0], (None, Some("oi".into()), false));
        assert!(stops[1..].iter().all(|s| *s == (Some(StopReason::Aborted), None, true)), "{stops:?}");

        // Os dois pedidos: o do Bash com a regra sugerida para `localSettings`, que vira sessão; o do Write com o
        // `acceptEdits`, cancelado pela CLI na interrupção.
        let asks: Vec<_> = frames.iter().filter_map(|f| match f { Frame::Permission(p) => Some(p), _ => None }).collect();
        assert_eq!(asks.len(), 2);
        assert_eq!((asks[0].tool.as_str(), asks[0].input["command"].is_string()), ("Bash", true));
        assert!(matches!(&asks[0].suggestions[..], [PermissionUpdate::AddRules { behavior: RuleBehavior::Allow, rules }] if rules[0].tool_name == "Bash"));
        assert_eq!(asks[0].suggestions[0].to_cli()["destination"], "session");
        assert!(asks[0].tool_use_id.as_deref().is_some_and(|id| id.starts_with("toolu_")));
        assert_eq!((asks[1].tool.as_str(), &asks[1].suggestions[..]), ("Write", &[PermissionUpdate::SetMode { mode: SessionMode::AcceptEdits }][..]));
        assert!(frames.contains(&Frame::RequestCancelled { request_id: asks[1].request_id.clone() }));
        // Pedido aberto e de volta ao trabalho.
        assert!(frames.contains(&Frame::State(SessionState::RequiresAction)));
        // O eco da resposta do host ao pedido do Bash chega como resposta com o id do pedido.
        assert!(frames.iter().any(|f| matches!(f, Frame::Response { request_id, outcome: Ok(r) } if *request_id == asks[0].request_id && r["behavior"] == "allow")));
    }

    #[test]
    fn turno_aberto_pela_cli_quando_o_segundo_plano_acaba() {
        let (_, frames, state) = read(BACKGROUND);
        assert!(state.tally.unknown.is_empty(), "{:?}", state.tally.unknown);
        let pos = |want: &dyn Fn(&Frame) -> bool, from: usize| frames[from..].iter().position(want).map(|i| i + from).unwrap();

        // O turno pedido acaba com o comando vivo.
        let first_end = pos(&|f| matches!(f, Frame::TurnEnded(_)), 0);
        let alive = frames[..first_end].iter().rev().find_map(|f| match f { Frame::BackgroundTasks(t) => Some(t.clone()), _ => None }).unwrap();
        assert!(matches!(&alive[..], [BackgroundTask { kind: Some(k), .. }] if k == "local_bash"));
        // Ele acaba: aviso, lista vazia e um turno novo sem mensagem do host.
        let done = pos(&|f| matches!(f, Frame::TaskNotification(n) if n.status == "completed"), first_end);
        assert!(matches!(&frames[done], Frame::TaskNotification(n) if n.task_id == alive[0].task_id));
        assert_eq!(frames[done + 1], Frame::BackgroundTasks(Vec::new()));
        let started = pos(&|f| matches!(f, Frame::TurnStarted { .. }), done);
        let end = pos(&|f| matches!(f, Frame::TurnEnded(_)), started);
        assert!(!frames[done..end].iter().any(|f| matches!(f, Frame::Lifecycle { .. })));
        let Frame::TurnEnded(spontaneous) = &frames[end] else { unreachable!() };
        assert_eq!((spontaneous.origin.as_deref(), spontaneous.messages.len()), (Some("task-notification"), 0));

        // O comando longo encerrado por `stop_task`: aviso `stopped`, lista vazia e nenhum turno depois.
        let stopped = pos(&|f| matches!(f, Frame::TaskNotification(n) if n.status == "stopped"), end);
        assert_eq!(frames[stopped + 1], Frame::BackgroundTasks(Vec::new()));
        assert!(!frames[stopped..].iter().any(|f| matches!(f, Frame::TurnStarted { .. } | Frame::TurnEnded(_))));
    }

    #[test]
    fn fila_conta_so_a_mensagem_marcada_como_humana() {
        let (_, frames, state) = read(QUEUE);
        assert!(state.tally.unknown.is_empty(), "{:?}", state.tally.unknown);
        let queued: Vec<_> = frames.iter().filter_map(|f| match f { Frame::TurnEnded(e) => Some(e.more_queued()), _ => None }).collect();
        assert_eq!(queued, [true, false]);
    }

    #[test]
    fn sugestoes_nunca_gravam_configuracao() {
        let suggestions = serde_json::json!([
            {"type": "addRules", "rules": [{"toolName": "Bash", "ruleContent": "npm test"}], "behavior": "allow", "destination": "localSettings"},
            {"type": "addRules", "rules": [{"toolName": "Read"}], "behavior": "allow", "destination": "userSettings"},
            {"type": "setMode", "mode": "acceptEdits", "destination": "projectSettings"},
            {"type": "setMode", "mode": "default", "destination": "session"},
            {"type": "setMode", "mode": "bypassPermissions", "destination": "session"},
            {"type": "setMode", "mode": "plan", "destination": "session"},
            {"type": "setMode", "mode": "auto", "destination": "session"},
            {"type": "addDirectories", "directories": ["/dados"], "destination": "localSettings"},
            {"type": "replaceRules", "rules": [{"toolName": "Bash"}], "behavior": "allow", "destination": "session"},
            {"type": "removeRules", "rules": [{"toolName": "Bash"}], "behavior": "deny", "destination": "session"},
            {"type": "removeDirectories", "directories": ["/"], "destination": "session"},
            {"type": "addRules", "rules": [], "behavior": "allow", "destination": "session"},
            {"type": "addRules", "rules": [{"toolName": " "}], "behavior": "allow", "destination": "session"},
            {"type": "addDirectories", "directories": [""], "destination": "session"},
            "solto",
        ]);
        let safe = safe_suggestions(&suggestions);
        assert_eq!(safe.len(), 5, "{safe:?}");
        assert!(matches!(safe[2], PermissionUpdate::SetMode { mode: SessionMode::AcceptEdits }));
        assert!(matches!(safe[3], PermissionUpdate::SetMode { mode: SessionMode::Default }));
        assert!(matches!(&safe[4], PermissionUpdate::AddDirectories { directories } if directories == &["/dados"]));
        let back: Vec<Value> = safe.iter().map(PermissionUpdate::to_cli).collect();
        assert!(back.iter().all(|v| v["destination"] == "session"), "{back:?}");
        assert_eq!(back[1], serde_json::json!({"type": "addRules", "rules": [{"toolName": "Read"}], "behavior": "allow", "destination": "session"}));
        assert!(safe_suggestions(&Value::Null).is_empty());
    }

    #[test]
    fn pedido_malformado_ou_desconhecido_e_recusado() {
        let no_tool = serde_json::json!({"type": "control_request", "request_id": "r1", "request": {"subtype": "can_use_tool", "input": {}}});
        assert_eq!(frame(&no_tool), Some(Frame::Unsupported { request_id: "r1".into(), subtype: "can_use_tool".into() }));
        let other = serde_json::json!({"type": "control_request", "request_id": "r2", "request": {"subtype": "hook_callback"}});
        assert_eq!(frame(&other), Some(Frame::Unsupported { request_id: "r2".into(), subtype: "hook_callback".into() }));
        let no_id = serde_json::json!({"type": "control_request", "request": {"subtype": "can_use_tool", "tool_name": "Bash", "input": {}}});
        assert_eq!(frame(&no_id), None);
        // Linha que não é JSON segue como no modo por turno.
        let line = read_line("texto solto", &mut ParseState::default());
        assert!(matches!(&line.events[..], [EventKind::Raw { .. }]) && line.frame.is_none());
    }

    #[test]
    fn invocacao_viva_e_a_do_turno_mais_o_protocolo() {
        let s = spec(AgentKind::ClaudeCode);
        let turn = Turn { resume: Some("sess-1".into()), ..Turn::first(&s) };
        let per_turn = crate::adapters::build_invocation(&s, "claude".into(), &turn);
        let live = invocation(&s, "claude".into(), &turn, Path::new("/dados/t"));
        assert_eq!(live.stdin, "");
        // A pasta de anexos vai liberada já sem anexo: depois de aberta, a CLI não libera outra.
        assert!(live.args.windows(2).any(|w| w == ["--add-dir", "/dados/t"]));
        assert!(live.args.windows(2).any(|w| w == ["--input-format", "stream-json"]));
        assert!(live.args.contains(&"--replay-user-messages".to_string()));
        assert!(live.env.contains(&(STATE_EVENTS_ENV.to_owned(), "1".to_owned())));
        let settings = |args: &[String]| args.windows(2).find(|w| w[0] == "--settings").map(|w| json(&w[1])).unwrap();
        assert_eq!(settings(&live.args), serde_json::json!({"env": {"CLAUDE_CODE_EXPERIMENTAL_CODE_MODE": "0"}, "idleCompaction": false}));
        // Fora isso, os mesmos argumentos, e o modo por turno não muda.
        let strip = |args: &[String]| {
            let mut out: Vec<String> = Vec::new();
            let mut it = args.iter();
            while let Some(a) = it.next() {
                match a.as_str() {
                    "--input-format" | "--settings" | "--add-dir" | PROMPT_TOOL_FLAG => { it.next(); }
                    "--replay-user-messages" => {}
                    _ => out.push(a.clone()),
                }
            }
            out
        };
        assert_eq!(strip(&live.args), strip(&per_turn.args));
        // Tarefa do usuário: os pedidos vão ao host, para as perguntas (ADR 0030); o modo por turno não pergunta.
        assert!(live.args.windows(2).any(|w| w == [PROMPT_TOOL_FLAG, "stdio"]), "{:?}", live.args);
        assert!(!per_turn.args.iter().any(|a| a == PROMPT_TOOL_FLAG));
        assert!(!per_turn.args.iter().any(|a| a == "--input-format" || a == "--replay-user-messages"));
        assert_eq!(settings(&per_turn.args), serde_json::json!({"env": {"CLAUDE_CODE_EXPERIMENTAL_CODE_MODE": "0"}}));
        assert_eq!(per_turn.stdin, "--faça algo");
        // A mensagem do turno leva os anexos, como o stdin do modo por turno.
        let with_file = Turn { attachments: vec![crate::model::Attachment { name: "a.txt".into(), path: "/dados/a.txt".into(), mime: "text/plain".into() }], ..turn };
        let msg = json(&turn_message(&with_file, "u1"));
        assert_eq!(msg["message"]["content"], crate::adapters::build_invocation(&s, "claude".into(), &with_file).stdin);
        assert_eq!(msg["uuid"], "u1");
    }

    #[test]
    fn imagem_pequena_vai_como_bloco_e_a_grande_pelo_caminho() {
        let dir = tempfile::tempdir().unwrap();
        let file = |name: &str, bytes: usize, mime: &str| {
            let path = dir.path().join(name);
            std::fs::write(&path, vec![7u8; bytes]).unwrap();
            crate::model::Attachment { name: name.into(), path: path.display().to_string(), mime: mime.into() }
        };
        let small = file("a.png", 12, "image/png");
        let big = file("b.jpg", INLINE_IMAGE_BYTES as usize + 1, "image/jpeg");
        let svg = file("c.svg", 10, "image/svg+xml");
        let avif = file("f.avif", 10, "image/avif");
        let text = file("d.txt", 10, "text/plain");
        let gone = crate::model::Attachment { name: "e.png".into(), path: dir.path().join("e.png").display().to_string(), mime: "image/png".into() };
        let turn = Turn { attachments: vec![small.clone(), big.clone(), svg.clone(), avif.clone(), text.clone(), gone.clone()], ..Turn::first(&spec(AgentKind::ClaudeCode)) };
        let msg = json(&turn_message(&turn, "u1"));
        let content = msg["message"]["content"].as_array().unwrap();
        assert_eq!(content.len(), 2, "{content:?}");
        assert_eq!(content[1], serde_json::json!({ "type": "image", "source": { "type": "base64", "media_type": "image/png", "data": "BwcHBwcHBwcHBwcH" } }));
        let text_block = content[0]["text"].as_str().unwrap();
        // As outras (SVG e AVIF, que a API não aceita em bloco) vão pelo caminho para a CLI ler; a do bloco fica citada
        // só como arquivo.
        let (read, inline) = text_block.split_once("Imagens anexadas").unwrap();
        for a in [&big, &svg, &avif, &text, &gone] {
            assert!(read.contains(&a.path), "{text_block}");
        }
        assert!(!read.contains(&small.path) && inline.contains(&small.path), "{text_block}");
        // Sem imagem que caiba, a mensagem é o texto de sempre.
        let plain = Turn { attachments: vec![big, text], ..turn };
        assert!(json(&turn_message(&plain, "u2"))["message"]["content"].is_string());
    }

    #[test]
    fn a_reconciliacao_segue_o_estado_que_os_controles_deixaram() {
        let s = spec(AgentKind::ClaudeCode);
        let first = Turn::first(&s);
        let inv = |autonomy, model: Option<&str>| {
            invocation(&TaskSpec { autonomy, model: model.map(String::from), ..s.clone() }, "claude".into(), &first, Path::new("/dados/t"))
        };
        // Abre com o Haiku; o turno seguinte pede o Sonnet.
        let open = inv(Autonomy::Full, Some("haiku"));
        let Reconcile::Keep(controls) = reconcile(&open, &inv(Autonomy::Full, Some("sonnet"))) else { panic!("reabriu") };
        let now = applied(&open, &controls);
        // Voltar ao que a abertura tinha é uma troca de verdade: o processo está com o Sonnet.
        assert_eq!(
            reconcile(&now, &inv(Autonomy::Full, Some("haiku"))),
            Reconcile::Keep(vec![Control::SetModel("haiku".into())])
        );
        assert_eq!(reconcile(&now, &inv(Autonomy::Full, Some("sonnet"))), Reconcile::Keep(Vec::new()));
        // Modelo escolhido por controle num processo aberto sem `--model`.
        let plain = inv(Autonomy::Full, None);
        let with_model = applied(&plain, &[Control::SetModel("opus".into())]);
        assert_eq!(reconcile(&with_model, &inv(Autonomy::Full, Some("opus"))), Reconcile::Keep(Vec::new()));
    }

    #[test]
    fn o_esforco_muda_por_controle_e_voltar_ao_padrao_reabre() {
        let s = spec(AgentKind::ClaudeCode);
        let first = Turn::first(&s);
        let inv = |model: &str, effort: Option<&str>| {
            let spec = TaskSpec { model: Some(model.into()), effort: effort.map(String::from), ..s.clone() };
            invocation(&spec, "claude".into(), &first, Path::new("/dados/t"))
        };
        let high = Control::SetEffort("high".into());
        for from in [None, Some("low")] {
            let open = inv("haiku", from);
            assert_eq!(reconcile(&open, &inv("haiku", Some("high"))), Reconcile::Keep(vec![high.clone()]));
            let now = applied(&open, std::slice::from_ref(&high));
            assert_eq!(reconcile(&now, &inv("haiku", Some("high"))), Reconcile::Keep(Vec::new()));
            assert_eq!(reconcile(&now, &inv("haiku", None)), Reconcile::Reopen);
        }
        // Com o modelo, o esforço vai de novo.
        assert_eq!(reconcile(&inv("haiku", Some("high")), &inv("sonnet", Some("high"))), Reconcile::Keep(vec![Control::SetModel("sonnet".into()), high]));
        // Um nível que a CLI ignoraria sem dizer.
        assert_eq!(reconcile(&inv("haiku", None), &inv("haiku", Some("ultra"))), Reconcile::Reopen);
    }

    /// Linhas do Claude Code 2.1.358 com um `sleep` mandado para o segundo plano.
    #[test]
    fn so_o_que_segura_o_turno_pode_ir_para_o_segundo_plano() {
        let mut state = ParseState::default();
        let mut held = |line: &str| {
            read_line(line, &mut state);
            !state.foreground.is_empty()
        };
        let started = r#"{"type":"system","subtype":"task_started","task_id":"b1","is_backgrounded":false,"task_type":"local_bash"}"#;
        assert!(held(started));
        assert!(!held(r#"{"type":"system","subtype":"background_tasks_changed","tasks":[{"task_id":"b1","task_type":"local_bash"}]}"#));
        assert!(held(started));
        assert!(!held(r#"{"type":"system","subtype":"task_updated","task_id":"b1","patch":{"is_backgrounded":true}}"#));
        assert!(held(started));
        assert!(!held(r#"{"type":"system","subtype":"task_notification","task_id":"b1","status":"completed"}"#));
        assert!(held(started));
        assert!(!held(r#"{"type":"result","subtype":"success"}"#));
        assert!(!held(r#"{"type":"system","subtype":"task_started","task_id":"b2","is_backgrounded":true}"#));
    }

    #[test]
    fn perguntas_so_vao_ao_host_na_sessao_viva_com_alguem_para_responder() {
        let s = spec(AgentKind::ClaudeCode);
        let first = Turn::first(&s);
        let asks = |spec: &TaskSpec, turn: &Turn| invocation(spec, "claude".into(), turn, Path::new("/dados/t")).args.windows(2).any(|w| w == [PROMPT_TOOL_FLAG, "stdio"]);
        assert!(asks(&s, &first));
        // No modo por turno ninguém responde.
        let per_turn = crate::adapters::build_invocation(&s, "claude".into(), &first);
        assert!(!per_turn.args.iter().any(|a| a == PROMPT_TOOL_FLAG));
        // Subtarefa, revisão e agendada também não.
        assert!(!asks(&s, &Turn { subtask: true, ..first.clone() }));
        assert!(!asks(&TaskSpec { review_of: Some(uuid::Uuid::nil()), ..s.clone() }, &first));
        assert!(!asks(&TaskSpec { repeat_daily: true, ..s.clone() }, &first));
        // O `dontAsk` (só leitura com Code Mode) não pergunta nada.
        let read_only = TaskSpec { autonomy: Autonomy::ReadOnly, ..s.clone() };
        assert!(!asks(&read_only, &Turn { code_mode: true, ..first.clone() }));
        // Entrar ou sair da só leitura troca flags: o processo reabre.
        let (full, plan) = (invocation(&s, "claude".into(), &first, Path::new("/dados/t")), invocation(&read_only, "claude".into(), &first, Path::new("/dados/t")));
        assert_eq!((reconcile(&full, &plan), reconcile(&plan, &full)), (Reconcile::Reopen, Reconcile::Reopen));
    }

    #[test]
    fn pedido_vira_evento_com_as_sugestoes_na_forma_do_app() {
        use crate::model::{PermissionSuggestion, RuleBehavior as B, SuggestedMode, ToolRule};
        let (_, frames, _) = read(TURNS);
        let asks: Vec<_> = frames.iter().filter_map(|f| match f { Frame::Permission(p) => Some(p), _ => None }).collect();
        let EventKind::PermissionRequest { request_id, tool, suggestions, tool_use_id, .. } = asks[0].event() else { panic!() };
        assert_eq!((request_id, tool, tool_use_id), (asks[0].request_id.clone(), "Bash".to_owned(), asks[0].tool_use_id.clone()));
        assert!(matches!(&suggestions[..], [PermissionSuggestion::AddRules { behavior: B::Allow, rules }] if matches!(&rules[..], [ToolRule { tool, content: Some(_) }] if tool == "Bash")));
        let EventKind::PermissionRequest { suggestions, .. } = asks[1].event() else { panic!() };
        assert_eq!(suggestions, [PermissionSuggestion::SetMode { mode: SuggestedMode::AcceptEdits }]);
        // No log e no app, em `snake_case`, sem destino.
        let json = serde_json::to_value(&suggestions[0]).unwrap();
        assert_eq!(json, serde_json::json!({"type": "set_mode", "mode": "accept_edits"}));
    }

    #[test]
    fn modo_e_modelo_mudam_por_controle_e_o_resto_reabre() {
        let s = spec(AgentKind::ClaudeCode);
        let first = Turn::first(&s);
        let open = invocation(&s, "claude".into(), &first, Path::new("/dados/t"));
        let next = |spec: &TaskSpec, turn: &Turn| invocation(spec, "claude".into(), turn, Path::new("/dados/t"));
        // A sessão retomada é definida na abertura.
        let later = Turn { resume: Some("sess-1".into()), ..first.clone() };
        assert_eq!(reconcile(&open, &next(&s, &later)), Reconcile::Keep(Vec::new()));

        let haiku = TaskSpec { model: Some("haiku".into()), ..s.clone() };
        assert_eq!(reconcile(&open, &next(&haiku, &later)), Reconcile::Keep(vec![Control::SetModel("haiku".into())]));
        // Só leitura que passa a ter o MCP troca flags e reabre; entre dois modos do `--permission-mode`, é controle.
        let plan = next(&TaskSpec { autonomy: Autonomy::ReadOnly, ..s.clone() }, &first);
        let mut other = plan.clone();
        let at = other.args.iter().position(|a| a == "plan").unwrap();
        other.args[at] = "default".into();
        assert_eq!(reconcile(&other, &plan), Reconcile::Keep(vec![Control::SetPermissionMode("plan".into())]));
        // Voltar ao modelo padrão, virar só leitura ou mudar a persona reabre.
        assert_eq!(reconcile(&next(&haiku, &first), &open), Reconcile::Reopen);
        assert_eq!(reconcile(&open, &plan), Reconcile::Reopen);
        assert_eq!(reconcile(&open, &next(&TaskSpec { role: None, ..s.clone() }, &first)), Reconcile::Reopen);

        // O MCP com outro token não reabre; com outro endereço, sim.
        let mcp = |url: &str, token: &str| Turn {
            orchestration: Some(crate::adapters::Orchestration { url: url.into(), omp_extension: None, agy_dir: None, token: token.into(), delegate: true }),
            ..first.clone()
        };
        let with_mcp = next(&s, &mcp("http://127.0.0.1:7317/mcp/a", "t1"));
        assert_eq!(reconcile(&with_mcp, &next(&s, &mcp("http://127.0.0.1:7317/mcp/a", "t2"))), Reconcile::Keep(Vec::new()));
        assert_eq!(reconcile(&with_mcp, &next(&s, &mcp("http://127.0.0.1:7317/mcp/b", "t1"))), Reconcile::Reopen);

        // Code Mode: o processo segue no modo dele e só reabre para retomar uma sessão que é do modo. Se a CLI o recusou
        // na abertura, a sessão diz que não é, e não há o que reabrir.
        let code = Turn { code_mode: true, ..first.clone() };
        let in_code = next(&s, &code);
        assert_eq!(reconcile(&in_code, &next(&s, &Turn { code_mode: true, ..later.clone() })), Reconcile::Keep(Vec::new()));
        assert_eq!(reconcile(&open, &in_code), Reconcile::Reopen);
        assert_eq!(reconcile(&in_code, &next(&s, &later)), Reconcile::Keep(Vec::new()));

        // Anexo numa pasta que o processo já liberou serve; numa pasta nova, reabre.
        let attach = |path: &str| Turn { attachments: vec![crate::model::Attachment { name: "a".into(), path: path.into(), mime: "text/plain".into() }], ..first.clone() };
        let with_dir = next(&s, &attach("/dados/t/a.txt"));
        assert_eq!(with_dir.args.iter().filter(|a| *a == "--add-dir").count(), 1);
        assert_eq!(reconcile(&with_dir, &next(&s, &attach("/dados/t/b.txt"))), Reconcile::Keep(Vec::new()));
        assert_eq!(reconcile(&with_dir, &next(&s, &first)), Reconcile::Keep(Vec::new()));
        // A pasta da tarefa já vai liberada na abertura sem anexo nenhum.
        assert_eq!(reconcile(&next(&s, &first), &with_dir), Reconcile::Keep(Vec::new()));
        assert_eq!(reconcile(&with_dir, &next(&s, &attach("/outra/b.txt"))), Reconcile::Reopen);
    }
}
