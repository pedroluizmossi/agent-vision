//! Google Antigravity (CLI `agy`, conferido com a 1.6.4).
//!
//! - **Prompt pelo stdin**, uma mensagem `{"event":"user","message":{"content":...}}` com `--input-format
//!   stream-json` (o `-p` exige o prompt no argv). A CLI não aceita imagem no stdin (`only "text"`): os anexos vão
//!   pelo caminho no fim do prompt, e o `read_file` dela lê imagens.
//! - **A função e as instruções vão como regras** ([`write_rules`]): a CLI não tem opção de texto de sistema, mas põe nele os
//!   `.agents/rules/*.md` das pastas do workspace, e relê os arquivos a cada mensagem (conferido com a 1.6.5). Na mensagem,
//!   os hooks do usuário tomavam as instruções por texto dele. Os subagents da CLI recebem as mesmas regras, e a conversa
//!   guarda a pasta: uma cópia dela, noutra tarefa, lê também as da original enquanto ela existir.
//! - **MCP por execução** só pela pasta extra (`--add-dir`) com `.agents/mcp_config.json`, que o `Manager` grava
//!   uma vez ([`Orchestration::agy_dir`]): o `--settings` recusa `mcpServers`, e os cabeçalhos do arquivo não
//!   expandem variáveis. O servidor é a ponte stdio `av mcp task`, que herda do `agy` o endereço
//!   (`AV_MCP_URL`) e o token (`AV_MCP_TOKEN`): o token nunca vai em arquivo nem no argv.
//! - **Autonomia pelas regras do `--settings`** (`permissions.allow`/`deny`): o `--mode plan` não bloqueia escrita
//!   no modo sem terminal, então o só leitura nega `write_file(*)` e `command(*)`. As ferramentas MCP são
//!   negadas sem regra, e as do agent-vision vão sempre liberadas (`mcp(agent_vision/*)`).
//! - **Sessão viva pela ponte `av agy-hub`** (ADR 0057): ela fala com o `agy --hub` e escreve as mesmas linhas do
//!   `stream-json`, mais as `{"event":"hub"}` ([`hub_frame`], [`hub_event`]). O `stream-json` direto fica no modo por turno: ele
//!   só lê a próxima mensagem depois do `result`.
//! - No modo por turno, o `usage` do `result` é o **acumulado da conversa** (`Result.cumulative`); o de cada `step_update` é do passo.
//!
//! PENDENTE (Antigravity): o login de assinatura não informa o nome do plano no stream nem no
//! `agy usage --json` (mas ter limites registrados já marca o custo como equivalente em API), e nada
//! foi conferido no Windows.

use super::*;
use crate::model::{Autonomy, Cumulative, FINAL_MARK, LimitStatus, PlanItem, PlanStatus, RETRYABLE_MARK, StopReason};

pub(super) struct Agy;

impl Adapter for Agy {
    fn missing_session(&self, line: &str, id: &str) -> bool {
        line == format!(r#"error: conversation "{id}" not found"#)
    }

    fn invocation(&self, spec: &TaskSpec, program: PathBuf, turn: &Turn) -> Invocation {
        agy_invocation(spec, program, turn)
    }

    fn plan_tool(&self, _turn: &Turn) -> Option<&'static str> {
        Some("update_steps")
    }

    fn parse(&self, v: &Value, state: &mut ParseState) -> Option<Vec<EventKind>> {
        parse_agy(v, state)
    }

    fn ignored(&self) -> &'static [&'static str] {
        AGY_IGNORED
    }

    /// O tipo da linha vem em `event`; no `step_update`, o tipo do passo decide o que a linha é.
    fn stream_name(&self, v: &Value) -> String {
        let kind = crate::formats::type_name(&v["event"]);
        if v["event"] == "step_update" {
            format!("{kind}/{}", crate::formats::type_name(&v["step_update"]["step_type"]))
        } else {
            kind
        }
    }

    /// Falhas da CLI chegam como `AGY_ERROR: {json}` no stderr (além do `status: ERROR` no `result`).
    fn parse_stderr(&self, line: String) -> EventKind {
        match line.trim_start().strip_prefix(ERROR_PREFIX) {
            Some(rest) => EventKind::Error { message: stderr_error(rest.trim()) },
            None => EventKind::Stderr { line },
        }
    }

    /// No terminal, a mesma pasta com o `mcp_config.json` e a regra que libera as ferramentas do agent-vision; o
    /// resto das permissões fica com quem digita.
    fn interactive_tools(&self, o: &Orchestration) -> (Vec<String>, Vec<(String, String)>) {
        let Some((mut args, env)) = mcp_args(o) else { return Default::default() };
        args.extend(["--settings".into(), settings(&[], true, false)]);
        if user_settings().is_some_and(|s| shares_server(&s)) {
            args.push("--no-server".into());
        }
        (args, env)
    }

    /// Modelo e tokens da conversa, do transcript que a CLI grava (o stream não diz o modelo).
    fn after_turn(&self, probe: &SessionProbe) -> Option<TurnExtras> {
        let home = crate::sessions::agy_home()?;
        let (model, tokens) = crate::sessions::agy_turn(&home, &probe.session)?;
        Some(TurnExtras { model, session_tokens: tokens, ..Default::default() })
    }

    fn login_status_args(&self) -> Option<&'static [&'static str]> {
        Some(&["login", "--status"])
    }

    /// `agy login --status` sai com 0 e `Signed in as <conta> (Google OAuth).` com login, e com 1 sem. Só o tipo
    /// entre parênteses é lido; a conta fica de fora.
    fn parse_login_status(&self, success: bool, output: &str) -> Option<(LoginState, Option<LoginMethod>)> {
        if !success {
            return Some((LoginState::LoggedOut, None));
        }
        let line = output.lines().map(str::trim).find(|l| l.starts_with("Signed in"))?;
        let kind = line.rsplit_once('(').map(|(_, rest)| rest.trim_end_matches(['.', ')']).to_ascii_lowercase()).unwrap_or_default();
        let method = if kind.contains("oauth") || kind.contains("google") {
            LoginMethod::Subscription
        } else if kind.contains("api key") || kind.contains("api_key") {
            LoginMethod::ApiKey
        } else {
            LoginMethod::Other
        };
        Some((LoginState::LoggedIn, Some(method)))
    }

    fn usage_limits_args(&self) -> Option<&'static [&'static str]> {
        Some(&["usage", "--json"])
    }

    fn parse_usage_limits(&self, success: bool, output: &str) -> Option<(Vec<UsageLimit>, Option<String>)> {
        if !success {
            return None;
        }
        let v = parse_json_payload(output)?;
        if v["status"].as_str().is_some_and(|s| s != "SUCCESS") {
            return None;
        }
        let groups = v["command"]["data"]["groups"].as_array()?;
        let multi_group = groups.len() > 1;
        let mut limits = Vec::new();
        for group in groups {
            let group_name = group["name"].as_str().map(str::trim).unwrap_or_default();
            let mut buckets: Vec<&Value> = group["buckets"].as_array().into_iter().flatten().collect();
            // Mantém a mesma ordem das outras CLIs: 5 horas antes de semanal.
            buckets.sort_by_key(|b| match b["window"].as_str() {
                Some("5h" | "five_hour") => 0u8,
                Some("weekly") => 1,
                _ => 2,
            });
            for bucket in buckets {
                let Some(remaining) = bucket["remaining_fraction"].as_f64() else { continue };
                let used_percent = ((1.0 - remaining) * 100.0).clamp(0.0, 100.0);
                let resets_at = bucket["reset_time"]
                    .as_str()
                    .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
                    .map(|t| t.with_timezone(&chrono::Utc));
                let base_window = match bucket["window"].as_str() {
                    Some("5h" | "five_hour") => "five_hour",
                    Some("weekly") => "weekly",
                    Some(other) if !other.is_empty() => other,
                    _ => bucket["id"].as_str().filter(|s| !s.is_empty()).unwrap_or("limit"),
                };
                let window = if multi_group && !group_name.is_empty() {
                    format!("{group_name} · {base_window}")
                } else {
                    base_window.to_owned()
                };
                limits.push(UsageLimit {
                    window,
                    used_percent: Some(used_percent),
                    resets_at,
                    status: if used_percent >= 100.0 { LimitStatus::Rejected } else { LimitStatus::Allowed },
                });
            }
        }
        (!limits.is_empty()).then_some((limits, None))
    }
}

/// Extrai o JSON da saída de um comando do `agy`, tolerando linhas de log antes ou depois.
fn parse_json_payload(output: &str) -> Option<Value> {
    let trimmed = output.trim();
    if let Ok(v) = serde_json::from_str::<Value>(trimmed) {
        return Some(v);
    }
    output.lines().rev().find_map(|line| {
        let line = line.trim();
        line.starts_with('{').then(|| serde_json::from_str::<Value>(line).ok()).flatten()
    })
}

const ERROR_PREFIX: &str = "AGY_ERROR:";

/// A mensagem de um `AGY_ERROR`: o `short_error` do JSON (ou `message`, direto ou em `error`) com o código e se vale
/// repetir, ou o texto inteiro.
fn stderr_error(rest: &str) -> String {
    let v: Value = serde_json::from_str(rest).unwrap_or(Value::Null);
    [&v["short_error"], &v["message"], &v["error"]["message"], &v["error"]]
        .into_iter()
        .find_map(|m| m.as_str().filter(|m| !m.trim().is_empty()))
        .map_or_else(|| rest.to_owned(), |m| failure_text(m, v["status"].as_str(), v["error_code"].as_u64(), v["retryable"].as_bool()))
}

/// O texto de uma falha com o que a CLI sabe dela: o estado (`status`, ou o do código gRPC ou HTTP) e se repetir resolve,
/// nas marcas que `FailureKind::classify` lê. Sem `retryable` (o hub não o manda), só contam as falhas passageiras do
/// servidor e a conexão cortada, que a CLI escreve como `unexpected EOF`: fora daqui, o mesmo texto é também erro de sintaxe do shell.
pub fn failure_text(message: &str, status: Option<&str>, code: Option<u64>, retryable: Option<bool>) -> String {
    let known = match code {
        Some(4 | 504) => Some("DEADLINE_EXCEEDED"),
        Some(8 | 429) => Some("RESOURCE_EXHAUSTED"),
        Some(14 | 502 | 503) => Some("UNAVAILABLE"),
        Some(16 | 401) => Some("UNAUTHENTICATED"),
        Some(13 | 500) => Some("INTERNAL"),
        _ => None,
    };
    let status = status.filter(|s| !s.is_empty() && *s != "UNKNOWN").or(known);
    let passing = matches!(status, Some("DEADLINE_EXCEEDED" | "UNAVAILABLE")) || message.to_lowercase().contains("unexpected eof");
    let retryable = retryable.or_else(|| passing.then_some(true));
    let mark = retryable.map(|yes| if yes { RETRYABLE_MARK } else { FINAL_MARK });
    let details: Vec<&str> = status.filter(|s| !message.contains(s)).into_iter().chain(mark).collect();
    if details.is_empty() { message.to_owned() } else { format!("{message} ({})", details.join("; ")) }
}

/// O `settings.json` do usuário no `agy`.
fn user_settings() -> Option<Value> {
    serde_json::from_slice(&std::fs::read(crate::sessions::agy_home()?.join("settings.json")).ok()?).ok()
}

/// O usuário ligou o servidor compartilhado (`sharedServer`, 1.6.0). Nele a CLI do terminal usa um processo que não herda o
/// ambiente dela, e o MCP da tarefa ficaria sem o token (conferido com o 1.6.4). O `--no-server` só vai nesse caso: uma versão
/// anterior o recusaria.
fn shares_server(settings: &Value) -> bool {
    settings["sharedServer"].as_str().is_some_and(|mode| mode != "off")
}

/// Tipos da saída `stream-json` do Antigravity que não viram evento (`event` ou `step_update/<step_type>`).
const AGY_IGNORED: &[&str] = &[
    // O eco do prompt e o aviso que a CLI põe no começo do turno: nada que o usuário não tenha mandado.
    "step_update/user_input",
    "step_update/system_message",
];

/// O esforço que o `--effort` aceita; fora dele, a CLI recusaria a invocação.
pub(crate) const EFFORTS: &[&str] = &["none", "low", "medium", "high", "xhigh", "max"];

/// A família e o esforço de uma variante (`gemini-4-neon-high`): a CLI lista uma por esforço, e aceita a família em
/// `--model` com o `--effort` à parte (conferido com a 1.6.5).
pub fn split_variant(id: &str) -> Option<(&str, &str)> {
    id.rsplit_once('-').filter(|(family, effort)| !family.is_empty() && EFFORTS.contains(effort))
}

/// O id de um modelo escrito pelo nome, como o `settings.json` do `agy` o guarda ("Gemini 4 Neon (High)").
pub fn model_slug(name: &str) -> String {
    name.to_lowercase().split(|c: char| !c.is_ascii_alphanumeric() && c != '.').filter(|p| !p.is_empty()).collect::<Vec<_>>().join("-")
}

/// O modelo padrão que o usuário escolheu no `agy`.
pub(crate) fn default_model() -> Option<String> {
    user_settings()?["model"].as_str().filter(|m| !m.trim().is_empty()).map(str::to_owned)
}

/// O `--settings` da invocação: as regras de permissão, com as ferramentas do agent-vision liberadas quando a
/// tarefa tem o MCP (sem regra, a CLI nega as ferramentas MCP no modo sem terminal). O acesso total (`full`) vai sem a sandbox do
/// terminal: ligada na configuração do usuário, ela tira a rede e o `~/.config` dos comandos, mesmo com
/// `--dangerously-skip-permissions` (conferido com a 1.6.5).
fn settings(deny: &[&str], mcp: bool, full: bool) -> String {
    let mut permissions = serde_json::Map::new();
    if mcp {
        permissions.insert("allow".into(), json!([format!("mcp({MCP_SERVER}/*)")]));
    }
    if !deny.is_empty() {
        permissions.insert("deny".into(), json!(deny));
    }
    let mut settings = json!({ "permissions": permissions });
    if full {
        settings["enableTerminalSandbox"] = false.into();
    }
    settings.to_string()
}

fn agy_invocation(spec: &TaskSpec, program: PathBuf, turn: &Turn) -> Invocation {
    // `--disable-slash-commands`: um prompt que começa com `/` é para o modelo, não um comando da CLI.
    let mut args: Vec<String> = ["--output-format", "stream-json", "--input-format", "stream-json", "--disable-slash-commands"]
        .map(String::from)
        .to_vec();
    if let Some(id) = &turn.resume {
        args.extend(["--conversation".into(), id.clone()]);
    }
    let effort = effort(spec).filter(|e| EFFORTS.contains(e));
    if let Some(model) = non_empty(&spec.model) {
        // A CLI recusa a variante de um esforço com outro no `--effort`: com os dois, vai a família.
        let family = effort.and_then(|_| split_variant(model)).map_or(model, |(family, _)| family);
        args.extend(["--model".into(), family.to_owned()]);
    }
    if let Some(effort) = effort {
        args.extend(["--effort".into(), effort.to_owned()]);
    }
    // A pasta dos anexos entra no workspace, senão a CLI não lê o arquivo.
    for dir in turn.attachment_dirs() {
        args.extend(["--add-dir".into(), dir]);
    }
    // A mesma pasta, se a mensagem tem anexo.
    if let Some(dir) = turn.rules_dir.as_ref().filter(|dir| !args.contains(dir)) {
        args.extend(["--add-dir".into(), dir.clone()]);
    }
    args.extend(super::shared_dir_args(spec));
    let (mcp, env) = turn.orchestration.as_ref().and_then(mcp_args).unwrap_or_default();
    let has_mcp = !mcp.is_empty();
    args.extend(mcp);
    match spec.autonomy {
        // O `--mode plan` não bloqueia escrita sem terminal (conferido na 1.5.30): o só leitura vai por `deny`,
        // que volta ao agent como erro da ferramenta sem encerrar o turno.
        Autonomy::ReadOnly => {
            args.extend(["--settings".into(), settings(&["write_file(*)", "command(*)"], has_mcp, false)]);
        }
        Autonomy::Full => {
            args.extend(["--dangerously-skip-permissions".into(), "--settings".into(), settings(&[], has_mcp, true)]);
        }
    }
    let stdin = format!("{}\n", turn_message(spec, turn));
    Invocation { program, args, stdin, env }
}

/// Diz de quem são as regras: os subagents da CLI também as leem, e não falam com o usuário nem delegam.
const RULES_SCOPE: &str = "Instruções do agent-vision para o agent principal desta conversa. Se outro agent abriu você como \
subagent, use-as só como contexto e responda a quem o abriu.";

/// Maior arquivo de regras: a CLI corta o que passa de 24.000 bytes (conferido com a 1.6.5). Somados, ela lê uns 60 KB, e o resto
/// vira uma lista de caminhos que o agent pode abrir.
const RULE_BYTES: usize = 20_000;

/// O nome dos arquivos de regras: `agent-vision-01.md`, na ordem em que a CLI os lê.
const RULE_PREFIX: &str = "agent-vision-";

fn rules_path(dir: &Path) -> PathBuf {
    dir.join(".agents").join("rules")
}

/// Os arquivos de regras do agent-vision que já estão na pasta.
fn rule_files(dir: &Path) -> Vec<PathBuf> {
    let entries = std::fs::read_dir(rules_path(dir)).into_iter().flatten().flatten();
    entries.filter(|e| e.file_name().to_string_lossy().starts_with(RULE_PREFIX)).map(|e| e.path()).collect()
}

/// Corta o texto em partes de até `max` bytes, de preferência entre parágrafos, e senão entre linhas.
fn split_text(mut text: &str, max: usize) -> Vec<&str> {
    let mut parts = Vec::new();
    while text.len() > max {
        let head = &text[..text.floor_char_boundary(max)];
        let at = head.rfind("\n\n").or_else(|| head.rfind('\n')).filter(|at| *at > 0).unwrap_or(head.len());
        parts.push(text[..at].trim_end());
        text = text[at..].trim_start_matches('\n');
    }
    parts.push(text);
    parts
}

/// Grava em `dir` a função e as instruções do turno, como regras que a CLI sempre aplica, e tira as que sobraram do turno
/// anterior. `false`: a tarefa não tem instruções.
pub(crate) fn write_rules(dir: &Path, spec: &TaskSpec, turn: &Turn) -> std::io::Result<bool> {
    let text = persona(spec, turn).map(|persona| format!("{RULES_SCOPE}\n\n{persona}"));
    let mut old = rule_files(dir);
    if let Some(text) = &text {
        std::fs::create_dir_all(rules_path(dir))?;
        for (i, part) in split_text(text, RULE_BYTES).into_iter().enumerate() {
            let path = rules_path(dir).join(format!("{RULE_PREFIX}{:02}.md", i + 1));
            let body = format!("---\ntrigger: always_on\n---\n{part}\n");
            // Um subagent do turno anterior ainda pode estar lendo: o que não mudou não é tocado.
            if std::fs::read_to_string(&path).ok().as_ref() != Some(&body) {
                std::fs::write(&path, body)?;
            }
            old.retain(|p| *p != path);
        }
    }
    for path in old {
        std::fs::remove_file(path)?;
    }
    Ok(text.is_some())
}

/// Leva à CLI do terminal as regras que o último turno gravou.
pub(crate) fn rules_args(dir: &Path) -> Vec<String> {
    if rule_files(dir).is_empty() { Vec::new() } else { vec!["--add-dir".into(), dir.display().to_string()] }
}

/// O prompt do turno. Sem as regras gravadas, a função e as instruções vão na frente do primeiro.
fn with_persona(spec: &TaskSpec, turn: &Turn, prompt: String) -> String {
    match (persona(spec, turn).filter(|_| turn.rules_dir.is_none()), &turn.resume) {
        (Some(persona), None) => format!("{persona}\n\n{prompt}"),
        _ => prompt,
    }
}

/// A mensagem do modo por turno, no stdin (uma linha NDJSON, sem `\n`).
fn turn_message(spec: &TaskSpec, turn: &Turn) -> String {
    json!({ "event": "user", "message": { "content": with_persona(spec, turn, turn.prompt_with_paths(false)) } }).to_string()
}

/// Sessão viva do Antigravity (ADR 0057): a ponte `av agy-hub`, que sobe o `agy --hub` deste `program`. As pastas dos anexos
/// vão em cada mensagem, e não aqui: uma mensagem com anexo entra no turno em andamento sem reabrir o processo.
pub(crate) fn live_invocation(spec: &TaskSpec, program: PathBuf, turn: &Turn, bridge: &Path) -> Invocation {
    let mut args = vec!["agy-hub".to_owned(), "--agy".into(), program.display().to_string()];
    if let Some(id) = &turn.resume {
        args.extend(["--conversation".into(), id.clone()]);
    }
    if let Some(model) = non_empty(&spec.model) {
        args.extend(["--model".into(), model.to_owned()]);
    }
    if let Some(effort) = effort(spec).filter(|e| EFFORTS.contains(e)) {
        args.extend(["--effort".into(), effort.to_owned()]);
    }
    if let Some(dir) = &turn.rules_dir {
        args.extend(["--add-dir".into(), dir.clone()]);
    }
    args.extend(super::shared_dir_args(spec));
    let (mcp, env) = turn.orchestration.as_ref().and_then(mcp_args).unwrap_or_default();
    args.extend(mcp);
    if spec.autonomy == Autonomy::ReadOnly {
        args.push("--read-only".into());
    }
    if claude::answerable(spec, turn) {
        args.push(ASK_FLAG.into());
    }
    Invocation { program: bridge.to_path_buf(), args, stdin: String::new(), env }
}

/// A ponte manda ao host as perguntas do agent, porque há quem responda.
pub(crate) const ASK_FLAG: &str = "--ask";

/// Uma mensagem para a ponte. A imagem que o modelo aceita vai pelo caminho, e a ponte a põe na mensagem.
fn bridge_message(kind: &str, id: &str, uuid: &str, text: String, turn: &Turn) -> String {
    let images: Vec<Value> = turn.attachments.iter().filter(|a| a.is_model_image()).map(|a| json!({ "path": a.path, "mime": a.mime })).collect();
    json!({ "type": kind, "id": id, "uuid": uuid, "text": text, "images": images, "dirs": turn.attachment_dirs() }).to_string()
}

/// A mensagem de um turno na sessão viva (uma linha NDJSON, sem `\n`).
pub(crate) fn live_turn_message(spec: &TaskSpec, turn: &Turn, uuid: &str) -> String {
    bridge_message("user", uuid, uuid, with_persona(spec, turn, turn.prompt_with_paths(false)), turn)
}

/// A mensagem que entra no turno em andamento ([`super::live::SendNow::Steer`]).
pub(crate) fn live_steer(turn: &Turn, uuid: &str) -> String {
    bridge_message("steer", &super::live::steer_id(uuid), uuid, turn.prompt_with_paths(false), turn)
}

pub(crate) fn live_interrupt(id: &str) -> String {
    json!({ "type": "interrupt", "id": id }).to_string()
}

pub(crate) fn live_stop_task(id: &str, task: &str) -> String {
    json!({ "type": "stop_task", "id": id, "task_id": task }).to_string()
}

/// O processo vivo serve para o próximo turno se a invocação não mudou (ignorando `--conversation`, que o processo
/// já tem em memória depois do primeiro turno).
pub(crate) fn live_reconcile(current: &Invocation, next: &Invocation) -> claude::session::Reconcile {
    super::live::reconcile_effort(AgentKind::Agy, current, next, |args| strip_flag(args, "--conversation"))
}

/// O esforço das mensagens seguintes: na ponte ele escolhe a variante do modelo, que vai em cada mensagem.
pub(crate) fn live_set_effort(id: &str, effort: &str) -> String {
    json!({ "type": "effort", "id": id, "effort": effort }).to_string()
}

fn strip_flag(args: &[&str], flag: &str) -> Vec<String> {
    let mut out = Vec::with_capacity(args.len());
    let mut i = 0;
    while i < args.len() {
        if args[i] == flag {
            i += 2;
        } else {
            out.push(args[i].to_owned());
            i += 1;
        }
    }
    out
}

/// Uma linha da ponte: o parser do modo por turno e, nas `{"event":"hub"}`, o quadro da sessão viva.
pub(crate) fn read_live_line(text: &str, state: &mut ParseState) -> claude::session::Line {
    use claude::session::{Frame, Line, TurnEnd};
    let text = text.trim();
    if text.is_empty() {
        return Line::default();
    }
    let Ok(v) = serde_json::from_str::<Value>(text) else {
        return Line { events: vec![EventKind::Raw { line: text.to_owned() }], frame: None };
    };
    let events = parse_value(AgentKind::Agy, &v, state);
    if v["hub"]["type"] == "commands" {
        state.commands = Some(v["hub"]["commands"].as_array().into_iter().flatten().filter_map(|c| {
            let command = super::live::SlashCommand::named(str_field(&c["name"])?).described(&c["description"]);
            Some(super::live::SlashCommand { skill: c["skill"] == true, ..command })
        }).collect());
    }
    let frame = match v["event"].as_str() {
        Some("result") => Some(Frame::TurnEnded(TurnEnd::default())),
        Some("hub") => hub_frame(&v["hub"]),
        _ => None,
    };
    if let Some(Frame::BackgroundTasks(tasks)) = &frame {
        state.running.agy_tasks(tasks, crate::sessions::agy_home().as_deref());
    }
    Line { events, frame }
}

/// O que uma linha `hub` diz à sessão viva. As que são só log ou estado da tarefa saem em [`hub_event`].
fn hub_frame(v: &Value) -> Option<claude::session::Frame> {
    use claude::session::{BackgroundTask, ControlError, Frame, PermissionRequest, TaskNotification};
    let response = |id: String| Frame::Response {
        request_id: id,
        outcome: str_field(&v["error"]).map_or(Ok(Value::Null), |message| Err(ControlError { message, code: None })),
    };
    Some(match v["type"].as_str()? {
        "ready" => response("ready".into()),
        "response" => response(str_field(&v["id"])?),
        "turn_started" => Frame::TurnStarted { session_id: None },
        "steer" => Frame::Steer { uuid: str_field(&v["uuid"])?, accepted: v["accepted"] == true },
        "steer_read" => Frame::SteerRead { uuid: str_field(&v["uuid"]) },
        "settled" => Frame::Settled,
        "background" => Frame::BackgroundTasks(
            v["tasks"]
                .as_array()?
                .iter()
                .filter_map(|t| Some(BackgroundTask { task_id: str_field(&t["task_id"])?, kind: str_field(&t["task_type"]), description: str_field(&t["description"]) }))
                .collect(),
        ),
        "task_ended" => Frame::TaskNotification(TaskNotification {
            task_id: str_field(&v["task_id"])?,
            tool_use_id: None,
            status: str_field(&v["status"])?,
            summary: str_field(&v["summary"]),
        }),
        "question" => Frame::Permission(PermissionRequest {
            request_id: str_field(&v["request_id"])?,
            tool: crate::model::QUESTION_TOOL.into(),
            input: v["input"].clone(),
            suggestions: Vec::new(),
            tool_use_id: str_field(&v["call_id"]),
            description: None,
        }),
        "question_cancelled" => Frame::RequestCancelled { request_id: str_field(&v["request_id"])? },
        _ => return None,
    })
}

/// Os eventos de uma linha `hub`: a nova tentativa, a janela do modelo e um erro da ponte.
fn hub_event(v: &Value) -> Vec<EventKind> {
    match v["type"].as_str() {
        Some("retry") => vec![EventKind::Retry {
            attempt: v["attempt"].as_u64().and_then(|n| u32::try_from(n).ok()),
            max: None,
            delay_ms: None,
            reason: str_field(&v["reason"]),
        }],
        Some("window") => vec![EventKind::Context { used: None, window: v["tokens"].as_u64() }],
        Some("error") => str_field(&v["message"]).map(|message| EventKind::Error { message }).into_iter().collect(),
        _ => Vec::new(),
    }
}

/// Variáveis de ambiente a mais para a CLI.
type Env = Vec<(String, String)>;

/// A pasta com o `mcp_config.json` do agent-vision e, no ambiente, o endereço da tarefa e o token, que a ponte
/// `av mcp task` herda. Sem a pasta (o daemon não achou o `av`), nada.
fn mcp_args(o: &Orchestration) -> Option<(Vec<String>, Env)> {
    let dir = o.agy_dir.as_ref()?;
    let env = vec![(crate::orchestration::OMP_URL_ENV.to_owned(), o.url.clone()), token_env(o)];
    Some((vec!["--add-dir".into(), dir.display().to_string()], env))
}

/// O `.agents/mcp_config.json` da pasta [`Orchestration::agy_dir`]: o servidor stdio `av mcp task`, sem endereço
/// nem token (os dois vêm do ambiente). `timeoutSeconds` é o par do `tool_timeout_sec` do Codex: o `wait` segura a
/// chamada por minutos.
pub(crate) fn mcp_config(av: &Path) -> Value {
    json!({ "mcpServers": { MCP_SERVER: {
        "command": av.display().to_string(),
        "args": ["mcp", "task"],
        "timeoutSeconds": 600,
    } } })
}

/// `usage` do Antigravity. A entrada não inclui a lida do cache (`cache_read_tokens` vem à parte, e o
/// `total_tokens` é entrada mais saída), e o raciocínio (`thinking_tokens`) já está na saída.
pub(crate) fn agy_tokens(usage: &Value) -> Option<TokenUsage> {
    let input = usage["input_tokens"].as_u64()?;
    let cached = usage["cache_read_tokens"].as_u64().unwrap_or(0);
    Some(TokenUsage { input: input + cached, output: usage["output_tokens"].as_u64().unwrap_or(0), cached, cache_write: 0 })
}

/// O plano que o agent mantém pelo `update_steps`, inteiro a cada chamada.
fn plan(steps: &Value) -> EventKind {
    let items = steps.as_array().into_iter().flatten().filter_map(|step| {
        let text = step["title"].as_str().map(str::trim).filter(|t| !t.is_empty())?.to_owned();
        let status = match step["status"].as_str() {
            Some("done" | "completed") => PlanStatus::Completed,
            Some("in_progress") => PlanStatus::InProgress,
            _ => PlanStatus::Pending,
        };
        Some(PlanItem { text, status })
    });
    EventKind::Plan { items: items.collect() }
}

/// A chamada de uma ferramenta: a do MCP (`call_mcp_tool`) vira `<servidor>.<ferramenta>`, como no Codex.
fn tool_call(info: &Value, name: &str, id: Option<String>, parent: Option<String>) -> EventKind {
    let params = &info["parameters"];
    if name == "call_mcp_tool"
        && let (Some(server), Some(tool)) = (params["ServerName"].as_str(), params["ToolName"].as_str())
    {
        return EventKind::ToolCall { id, name: format!("{server}.{tool}"), input: params["Arguments"].clone(), parent, script: None, full_content: None };
    }
    EventKind::ToolCall { id, name: name.to_owned(), input: params.clone(), parent, script: None, full_content: None }
}

/// A imagem que o `read_file` leu. O stream não traz os bytes (conferido só com texto, que volta como um resumo; numa
/// imagem a saída vem vazia): vai o caminho dos parâmetros, para o `Manager` ler o arquivo se ele estiver numa pasta
/// da tarefa.
fn image_read(name: &str, params: &Value) -> Option<crate::model::ToolImage> {
    if !matches!(name, "read_file" | "view_file") {
        return None;
    }
    let path = params["Path"].as_str().or_else(|| params["AbsolutePath"].as_str())?;
    let ext = path.rsplit_once('.')?.1.to_ascii_lowercase();
    matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "gif" | "webp" | "avif" | "svg").then(|| crate::model::ToolImage {
        name: String::new(),
        mime: String::new(),
        data: None,
        source_path: Some(path.to_owned()),
    })
}

/// As ações que a CLI negou sem regra (`denied_actions` do `result`), como texto.
fn denied_actions(result: &Value) -> Vec<String> {
    result["denied_actions"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|a| match (a["action"].as_str(), a["display_name"].as_str()) {
            (Some(action), Some(name)) => format!("{action} ({name})"),
            (Some(action), None) => action.to_owned(),
            _ => a.to_string(),
        })
        .collect()
}

/// `None` quando a linha não é de um tipo que o parser lê.
fn parse_agy(v: &Value, state: &mut ParseState) -> Option<Vec<EventKind>> {
    let mut out = Vec::new();
    match v["event"].as_str() {
        Some("init") => {
            state.step = None;
            state.partial = None;
            if let Some(id) = str_field(&v["conversation_id"]) {
                out.push(EventKind::SessionStarted { session_id: id, model: None, commands: Vec::new(), command_details: Vec::new() });
            }
        }
        Some("step_update") => {
            let step = &v["step_update"];
            let index = step["step_index"].as_u64();
            // A ponte da sessão viva diz se é a primeira linha da ferramenta: lá elas correm em paralelo entre si e com a
            // resposta, e a numeração não serve para separar.
            let first = step["first"].as_bool();
            // Passo novo: o texto parcial do anterior não continua neste.
            let new_step = first.unwrap_or(state.step != index);
            if new_step && first.is_none() {
                state.step = index;
                state.partial = None;
            }
            let done = step["state"] != "ACTIVE";
            match step["step_type"].as_str() {
                Some("user_input" | "system_message") => {}
                // A CLI compactou a conversa sozinha: o `/compact` não chega ao modelo.
                Some("checkpoint") if step["state"] == "DONE" => {
                    out.push(EventKind::Compacted { trigger: Some(crate::model::CompactTrigger::Auto), before: None, after: None, duration_ms: None });
                }
                Some("checkpoint") => {}
                // Uma chamada ao modelo falhou, sem o motivo (1.6.4): a CLI tenta de novo por minutos, ou o `result` vem logo
                // atrás. A ponte manda `retry`, com a tentativa.
                Some("error_message") => {
                    out.push(EventKind::Retry { attempt: None, max: None, delay_ms: None, reason: None });
                }
                // O raciocínio, que só a ponte manda: em pedaços, e inteiro quando a resposta começa.
                Some("agent_thinking") => {
                    if done {
                        state.partial = None;
                        push_text(&mut out, step["text"].as_str(), true);
                    } else {
                        out.extend(state.push_partial(true, step["text_delta"].as_str()));
                    }
                }
                // A resposta chega em pedaços (`text_delta`) e fecha com `state: DONE`, que traz o uso do passo.
                Some("agent_response") => {
                    let partial = state.push_partial(false, step["text_delta"].as_str());
                    if !done {
                        out.extend(partial);
                    } else {
                        let partial = state.partial.take().map(|(_, text)| text);
                        // A ponte manda o texto inteiro no fim.
                        let text = str_field(&step["text"]).or(partial).unwrap_or_default();
                        if !text.trim().is_empty() {
                            state.last_message = Some(text.trim().to_owned());
                        }
                        push_text(&mut out, Some(&text), false);
                        if let Some(t) = agy_tokens(&step["usage"]) {
                            out.push(EventKind::Context { used: Some(t.input + t.output), window: state.window });
                        }
                    }
                }
                // Uma ferramenta: `ACTIVE` com os parâmetros, depois `DONE` com `output` ou `ERROR` com `error`. O
                // passo é o id que liga a chamada ao resultado.
                Some("tool") => {
                    let info = &step["tool_info"];
                    let name = step["tool_name"].as_str().or_else(|| info["name"].as_str()).unwrap_or("tool");
                    let id = str_field(&step["call_id"]).or_else(|| index.map(|i| format!("step-{i}")));
                    // A chamada de um subagent, dentro da que o abriu.
                    let parent = str_field(&step["parent"]);
                    if new_step {
                        out.push(tool_call(info, name, id.clone(), parent.clone()));
                        if name == "update_steps" && parent.is_none() {
                            out.push(plan(&info["parameters"]["steps"]));
                        }
                    }
                    if done {
                        let failed = step["state"] == "ERROR" || !info["error"].is_null();
                        let payload = match info["error"]["message"].as_str() {
                            Some(message) if failed => Value::String(message.to_owned()),
                            _ if failed => info["error"].clone(),
                            _ => info["output"].clone(),
                        };
                        let mut result = tool_result_of(id, &payload, failed, parent);
                        // A leitura de uma imagem só traz o caminho: quem grava o evento busca o arquivo.
                        if let EventKind::ToolResult { images, .. } = &mut result && images.is_empty() && !failed {
                            images.extend(image_read(name, &info["parameters"]));
                        }
                        out.push(result);
                    }
                }
                _ => return None,
            }
        }
        Some("result") => {
            state.step = None;
            state.partial = None;
            // Sai em todo fim de turno, usada ou não: o estado segue para o próximo.
            let said = state.last_message.take();
            let result = &v["result"];
            let status = result["status"].as_str().unwrap_or("SUCCESS");
            // Ação negada sem regra: a CLI encerra o turno ali, e o motivo vira um erro claro no log. O turno só conta
            // como falha pelo `status`: a negação é do agent, como no Claude Code e no Codex.
            let denied = denied_actions(result);
            if !denied.is_empty() {
                out.push(EventKind::Error {
                    message: format!("o Antigravity negou sem ninguém para aprovar: {}", denied.join(", ")),
                });
            }
            let is_error = status != "SUCCESS";
            let response = result["response"].as_str().map(str::trim).filter(|t| !t.is_empty()).map(str::to_owned);
            let error = result["error"]["message"].as_str().or_else(|| result["error"].as_str()).map(str::to_owned);
            // A ponte conta o uso do turno por modelo; o `stream-json`, o total da conversa.
            let by_model: Option<Vec<crate::model::ModelTurn>> = result["usage_by_model"].as_object().map(|models| {
                models.iter().filter_map(|(model, usage)| Some(crate::model::ModelTurn { model: model.clone(), tokens: agy_tokens(usage)?, cost_usd: None })).collect()
            });
            let tokens = match &by_model {
                Some(parts) => (!parts.is_empty()).then(|| parts.iter().fold(TokenUsage::default(), |sum, p| sum + p.tokens)),
                None => agy_tokens(&result["usage"]),
            };
            let cumulative = Cumulative { cost: false, tokens: by_model.is_none() };
            out.push(EventKind::Result {
                text: response.or_else(|| error.filter(|_| is_error)).or(said),
                is_error,
                cost_usd: None,
                // O `duration_seconds` do Antigravity é o tempo de relógio desde o 1º turno da conversa (inclui o
                // tempo ocioso entre turnos), não a duração deste turno; o `Runner` mede o tempo real do turno.
                duration_ms: None,
                tokens,
                model: None,
                stop: match status {
                    "SUCCESS" => None,
                    "CANCELLED" | "CANCELED" | "ABORTED" => Some(StopReason::Aborted),
                    _ => Some(StopReason::Error),
                },
                by_model: by_model.unwrap_or_default(),
                // O `usage` do `result` é o total da conversa (`num_turns` conta os turnos dela).
                cumulative,
            });
        }
        Some("hub") => {
            // Guardada: ela pode chegar antes do primeiro uso, e sozinha não diz quanto do contexto está em uso.
            if v["hub"]["type"] == "window" {
                state.window = v["hub"]["tokens"].as_u64();
            }
            out.extend(hub_event(&v["hub"]));
        }
        _ => return None,
    }
    Some(out)
}

#[cfg(test)]
mod live_state_tests {
    use super::*;

    #[test]
    fn raciocinio_da_ponte_sai_aos_pedacos_e_inteiro_antes_da_resposta() {
        let mut state = ParseState::default();
        let mut read = |step: &str| read_live_line(&format!(r#"{{"event":"step_update","step_update":{{"step_index":2,{step}}}}}"#), &mut state).events;
        let partial = |thinking, text: &str| vec![EventKind::Partial { thinking, text: text.into() }];
        assert_eq!(read(r#""step_type":"agent_thinking","state":"ACTIVE","text_delta":"Vou ""#), partial(true, "Vou "));
        assert_eq!(read(r#""step_type":"agent_thinking","state":"ACTIVE","text_delta":"ler""#), partial(true, "Vou ler"));
        assert_eq!(read(r#""step_type":"agent_thinking","state":"DONE","text":"Vou ler.""#), vec![EventKind::Thinking { text: "Vou ler.".into() }]);
        assert_eq!(read(r#""step_type":"agent_response","state":"ACTIVE","text_delta":"6""#), partial(false, "6"));
        assert_eq!(read(r#""step_type":"agent_response","state":"DONE","text":"6""#), vec![EventKind::Message { text: "6".into() }]);
    }

    #[test]
    fn servidor_compartilhado_so_conta_ligado() {
        assert!(shares_server(&json!({ "sharedServer": "attach" })) && shares_server(&json!({ "sharedServer": "auto-start" })));
        assert!(!shares_server(&json!({ "sharedServer": "off" })) && !shares_server(&json!({})));
    }

    #[test]
    fn result_limpa_passo_e_parcial_para_o_turno_seguinte_na_sessao_viva() {
        let mut state = ParseState::default();
        // Turno 1 termina no step_index 0 com texto parcial ainda aberto (ex.: interrompido antes do DONE).
        let _ = read_live_line(
            r#"{"event":"step_update","step_update":{"step_index":0,"step_type":"agent_response","state":"ACTIVE","text_delta":"turno1"}}"#,
            &mut state,
        );
        let end = read_live_line(r#"{"event":"result","result":{"status":"CANCELLED"}}"#, &mut state);
        assert!(end.frame.is_some());

        // Turno 2 começa de novo no step_index 0 com uma ferramenta: não pode perder o ToolCall.
        let tool_start = read_live_line(
            r#"{"event":"step_update","step_update":{"step_index":0,"step_type":"tool","state":"ACTIVE","tool_name":"read_file","tool_info":{"name":"read_file","parameters":{"Path":"a.rs"}}}}"#,
            &mut state,
        );
        assert!(
            tool_start.events.iter().any(|e| matches!(e, EventKind::ToolCall { name, .. } if name == "read_file")),
            "ToolCall do turno 2 foi descartado por step_index repetido: {:?}",
            tool_start.events
        );

        // E um agent_response no turno seguinte não pode concatenar o parcial do turno anterior.
        let partial = read_live_line(
            r#"{"event":"step_update","step_update":{"step_index":1,"step_type":"agent_response","state":"ACTIVE","text_delta":"turno2"}}"#,
            &mut state,
        );
        assert_eq!(partial.events, vec![EventKind::Partial { thinking: false, text: "turno2".into() }]);
    }
}
