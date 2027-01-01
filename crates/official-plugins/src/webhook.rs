//! O plugin de webhook: um POST numa URL do usuário (Slack, Discord, ntfy, um script) quando uma tarefa conclui, falha, é
//! cancelada, fica pronta para revisar ou passa a esperar o usuário.
//!
//! Ele só usa o que qualquer plugin tem: as mudanças das tarefas (`changes`) e a API (`GET /api/tasks/{id}/brief`). O que é dos
//! oficiais é o envio (`server/post`), que aceita `http://` e a rede do usuário.
//!
//! - **Cada aviso sai uma vez, na ordem do feed.** O lote pode voltar (prazo vencido, erro): o que já saiu fica lembrado em
//!   [`Progress`], e a resposta diz até onde o lote foi (`confirmed`).
//! - **Falha de rede, 5xx e 429:** até [`ATTEMPTS`] tentativas, com espera crescente (no 429, a que o serviço pediu). Outra
//!   resposta fora de 2xx não se repete.
//! - **Um lote não segura o daemon** além de [`Pace::batch`]: o que falta volta no próximo pedido.
//! - **Mudança com mais de [`MAX_AGE_HOURS`] horas** é descartada: o daemon ficou parado muito tempo.
//! - **Desligado, as mudanças passam sem aviso:** ligar depois não despeja o passado.
//! - **A falha de quem já voltou a trabalhar não avisa** (a tarefa que o reinício interrompeu e o daemon retomou): ela ainda
//!   não acabou.
//! - **O que espera o usuário** (`question`, `permission`, `approval`) só sai se ainda espera: a resposta é conferida antes de cada
//!   tentativa. O daemon conta quem pergunta e o começo da pergunta; comando, caminho e argumentos nunca chegam aqui.
//! - **O turno que acaba numa pergunta avisa uma vez:** com `question` ligado, a pergunta vai no lugar do fim.

use std::collections::HashSet;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use av_plugin_sdk::{Context, Error, Plugin, codes};
use chrono::{DateTime, Utc};
use serde_json::{Map, Value, json};

use crate::{Input, Official, Output, Server, invalid};

pub const OFFICIAL: Official = Official {
    manifest: include_str!("../webhook/plugin.toml"),
    schema: include_str!("../webhook/settings.schema.json"),
    cli: None,
    auth: |_, _| Vec::new(),
    account: |host, _| host.to_owned(),
    refused: |_| false,
    git_helper: |_, _| None,
    server: Some(|config, _| Ok(Server { url: address(config)?.to_owned(), token: String::new() })),
    runs_cli: false,
    runs_process: false,
    key: None,
    run,
};

fn run(input: Input, output: Output) -> std::io::Result<()> {
    av_plugin_sdk::run_with(Webhook::default(), input, output)
}

/// Tentativas de um aviso.
const ATTEMPTS: usize = 3;
const MAX_AGE_HOURS: i64 = 24;
/// O resumo no texto do aviso.
const SUMMARY_CHARS: usize = 400;

fn address(config: &Map<String, Value>) -> Result<&str, String> {
    let url = config.get("url").and_then(Value::as_str).unwrap_or_default().trim();
    let valid = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://")).is_some_and(|rest| !rest.is_empty());
    if valid { Ok(url) } else { Err("a URL do webhook precisa começar com http:// ou https://".into()) }
}

/// Os tempos do envio. Os testes encurtam.
#[derive(Debug, Clone)]
struct Pace {
    /// Espera antes da 2.ª e da 3.ª tentativa.
    delays: [Duration; ATTEMPTS - 1],
    /// Quanto um pedido `changes` pode levar antes de responder com o que já fez. O daemon espera 30 s, e um POST leva até 10.
    batch: Duration,
    /// Quanto um aviso pode segurar os seguintes, somando as esperas.
    notice: Duration,
}

impl Default for Pace {
    fn default() -> Self {
        Self { delays: [Duration::from_secs(2), Duration::from_secs(8)], batch: Duration::from_secs(18), notice: Duration::from_secs(60) }
    }
}

/// Até onde o feed foi, e o aviso que ainda não saiu.
#[derive(Default)]
struct Progress {
    /// O último `seq` tratado.
    done: u64,
    retry: Option<Retry>,
}

struct Retry {
    seq: u64,
    failed: usize,
    /// Quando o aviso foi tentado pela primeira vez.
    since: Instant,
    at: Instant,
}

#[derive(Default)]
struct Webhook {
    pace: Pace,
    /// A trava também põe os pedidos em fila: o lote repetido espera o que ainda está sendo tratado.
    progress: Mutex<Progress>,
}

const WAITS: [&str; 3] = ["question", "permission", "approval"];

/// O que a mudança conta, se o usuário quer saber. Um fim pode ser uma pergunta: quem diz é a tarefa ([`open_wait`]).
fn event_of(change: &Value, config: &Map<String, Value>) -> Option<&'static str> {
    const SETTLED: [&str; 4] = ["completed", "failed", "cancelled", "review"];
    if change["kind"] == "waiting" {
        return WAITS.into_iter().find(|kind| change["wait"]["kind"] == *kind && flag(config, kind));
    }
    let status = |key: &str| change[key].as_str().unwrap_or_default();
    // Mesclar o que estava em revisão, ou anotar o que já tinha terminado, não é outro fim.
    if change["kind"] != "status" || SETTLED.contains(&status("from_status")) {
        return None;
    }
    let event = SETTLED.into_iter().find(|event| *event == status("to_status"))?;
    (flag(config, event) || may_ask(event, config)).then_some(event)
}

/// O turno que acabou bem pode ter acabado numa pergunta.
fn may_ask(event: &str, config: &Map<String, Value>) -> bool {
    matches!(event, "completed" | "review") && flag(config, "question")
}

/// A espera que a mudança conta, se ela ainda está aberta: a do fim de um turno não tem id.
fn open_wait(change: &Value, brief: &Value) -> Option<Value> {
    let (kind, id) = match change["kind"].as_str() {
        Some("waiting") => (change["wait"]["kind"].as_str()?, &change["wait"]["id"]),
        _ => ("question", &Value::Null),
    };
    brief["waits"].as_array()?.iter().find(|wait| wait["kind"] == kind && wait["id"] == *id).cloned()
}

fn flag(config: &Map<String, Value>, key: &str) -> bool {
    config.get(key).and_then(Value::as_bool).unwrap_or(false)
}

/// A tarefa passa nos filtros de subtarefa, projeto e etiqueta?
fn wanted(brief: &Value, config: &Map<String, Value>) -> bool {
    let chosen = |key: &str| {
        let list: HashSet<&str> = config.get(key).and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).collect();
        list.is_empty() || brief[key].as_array().into_iter().flatten().filter_map(Value::as_str).any(|own| list.contains(own))
    };
    (brief["parent_id"].is_null() || flag(config, "subtasks")) && chosen("projects") && chosen("labels")
}

fn text(event: &str, brief: &Value) -> String {
    let what = match event {
        "completed" => "concluiu",
        "failed" => "falhou",
        "cancelled" => "foi cancelada",
        _ => "terminou e aguarda revisão",
    };
    let part = |key: &str| brief[key].as_str().unwrap_or_default();
    let mut out = format!("Tarefa do {} {what}: {}", part("agent_label"), part("title"));
    let cause = match part("failure") {
        "rate_limit" => "limite de uso",
        "auth" => "CLI sem login",
        "network" => "rede",
        "context" => "contexto esgotado",
        "timeout" => "tempo máximo",
        _ => "",
    };
    if event == "failed" && !cause.is_empty() {
        out.push_str(&format!(" [causa: {cause}]"));
    }
    if let Some(cost) = brief["cost_usd"].as_f64() {
        out.push_str(&format!(" (US$ {cost:.2})"));
    }
    let summary = part("summary").trim();
    if !summary.is_empty() {
        let kept: String = summary.chars().take(SUMMARY_CHARS).collect();
        let more = if kept.len() < summary.len() { "…" } else { "" };
        out.push_str(&format!("\n{}{more}", kept.trim_end()));
    }
    out
}

fn wait_text(event: &str, wait: &Value) -> String {
    let part = |key: &str| wait[key].as_str().unwrap_or_default();
    let what = match event {
        "question" => "perguntou".to_owned(),
        "permission" => format!("pede permissão para usar {}", part("tool")),
        _ => format!("pede a sua aprovação para {}", part("tool")),
    };
    let mut out = format!("{} {what}: {}", part("who"), part("title"));
    if !part("text").is_empty() {
        out.push_str(&format!("\n{}", part("text")));
    }
    out
}

/// O corpo de uma espera. Sem o pedido da tarefa, a pasta nem o resumo: o que se pede pode estar neles.
fn wait_payload(event: &str, brief: &Value, wait: &Value, format: &str) -> (&'static str, String) {
    let message = wait_text(event, wait);
    if format == "text" {
        return ("text/plain; charset=utf-8", message);
    }
    let mut task: Map<String, Value> = ["id", "agent", "labels", "parent_id", "status"].into_iter().map(|key| (key.to_owned(), brief[key].clone())).collect();
    task.insert("title".into(), wait["title"].clone());
    let ask = json!({ "who": wait["who"], "text": wait["text"], "tool": wait["tool"] });
    ("application/json", json!({ "text": message, "content": message, "event": event, "task": task, "ask": ask }).to_string())
}

/// O tipo e o corpo do POST.
fn payload(event: &str, brief: &Value, format: &str) -> (&'static str, String) {
    let message = text(event, brief);
    if format == "text" {
        return ("text/plain; charset=utf-8", message);
    }
    let keys = ["id", "agent", "title", "role", "prompt", "cwd", "labels", "parent_id", "failure", "cost_usd", "summary", "branch"];
    let mut task: Map<String, Value> = keys.into_iter().map(|key| (key.to_owned(), brief[key].clone())).collect();
    // O estado é o da mudança: a tarefa pode ter andado depois dela.
    task.insert("status".into(), json!(event));
    ("application/json", json!({ "text": message, "content": message, "event": event, "task": task }).to_string())
}

/// Por que um POST não valeu.
struct Refused {
    why: String,
    /// Vale tentar de novo, e quanto o serviço pediu para esperar.
    again: Option<Duration>,
}

/// Um aviso pronto para sair.
struct Notice<'a> {
    event: &'a str,
    brief: &'a Value,
    /// A mudança e o que ela espera do usuário.
    wait: Option<(&'a Value, Value)>,
}

impl Notice<'_> {
    /// O usuário já respondeu. Sem conseguir ler, o aviso sai: perder um é pior.
    fn answered(&self, ctx: &Context) -> bool {
        let Some((change, _)) = &self.wait else { return false };
        match ctx.get(&format!("/api/tasks/{}/brief", change["task_id"].as_str().unwrap_or_default())) {
            Ok(reply) if reply.is_success() => open_wait(change, &reply.body).is_none(),
            Ok(reply) => reply.status == 404,
            Err(_) => false,
        }
    }
}

fn post(ctx: &Context, config: &Map<String, Value>, notice: &Notice) -> Result<(), Refused> {
    let format = config.get("format").and_then(Value::as_str).unwrap_or("json");
    let (kind, body) = match &notice.wait {
        Some((_, wait)) => wait_payload(notice.event, notice.brief, wait, format),
        None => payload(notice.event, notice.brief, format),
    };
    let reply = ctx.request("server/post", json!({ "config": config, "content_type": kind, "body": body }));
    let reply = reply.map_err(|e| Refused { again: (e.code != codes::NOT_CONFIGURED).then_some(Duration::ZERO), why: e.message })?;
    let status = reply["status"].as_u64().unwrap_or_default();
    if (200..300).contains(&status) {
        return Ok(());
    }
    let asked = Duration::from_secs(reply["retry_after"].as_u64().unwrap_or_default());
    Err(Refused { why: format!("o webhook respondeu {status}"), again: (status == 429 || status >= 500).then_some(asked) })
}

/// O que fazer com uma mudança.
enum Step {
    Done,
    /// O tempo do lote acabou: o resto volta depois.
    Later,
}

impl Webhook {
    fn changes(&self, ctx: &Context, params: &Value) -> Value {
        let mut progress = self.progress.lock().unwrap_or_else(|e| e.into_inner());
        let until = Instant::now() + self.pace.batch;
        let config = ctx.config();
        let changes = params["changes"].as_array().map(Vec::as_slice).unwrap_or_default();
        for (at, change) in changes.iter().enumerate() {
            let seq = change["seq"].as_u64().unwrap_or_default();
            if seq <= progress.done {
                continue;
            }
            if let Step::Later = self.change(ctx, &config, change, &changes[at + 1..], until, &mut progress.retry) {
                return json!({ "confirmed": progress.done.max(changes[0]["seq"].as_u64().unwrap_or_default().saturating_sub(1)) });
            }
            progress.done = seq;
            progress.retry = None;
        }
        json!({})
    }

    fn change(&self, ctx: &Context, config: &Map<String, Value>, change: &Value, after: &[Value], until: Instant, retry: &mut Option<Retry>) -> Step {
        let Some(event) = event_of(change, config).filter(|_| flag(config, "enabled")) else { return Step::Done };
        let at = change["at"].as_str().and_then(|at| at.parse::<DateTime<Utc>>().ok());
        if at.is_none_or(|at| Utc::now().signed_duration_since(at).num_hours() >= MAX_AGE_HOURS) {
            return Step::Done;
        }
        let task = change["task_id"].as_str().unwrap_or_default();
        let brief = match ctx.get(&format!("/api/tasks/{task}/brief")) {
            Ok(reply) if reply.is_success() => reply.body,
            // A tarefa foi apagada: não há o que contar.
            Ok(reply) if reply.status == 404 => return Step::Done,
            // O daemon não conseguiu ler agora (o banco ocupado): o aviso espera, sem segurar os seguintes para sempre.
            Ok(reply) => {
                let seq = change["seq"].as_u64().unwrap_or_default();
                let now = Instant::now();
                let state = retry.take().filter(|r| r.seq == seq).unwrap_or(Retry { seq, failed: 0, since: now, at: now });
                if reply.status < 500 || state.since.elapsed() >= self.pace.notice {
                    ctx.warn(format!("aviso da tarefa {task} não saiu: o daemon respondeu {}", reply.status));
                    return Step::Done;
                }
                *retry = Some(state);
                return Step::Later;
            }
            Err(e) => {
                ctx.warn(format!("tarefa {task}: {}", e.message));
                return Step::Later;
            }
        };
        if !wanted(&brief, config) || event == "failed" && back(&brief, task, after) {
            return Step::Done;
        }
        let waiting = change["kind"] == "waiting";
        let wait = if waiting || may_ask(event, config) { open_wait(change, &brief) } else { None };
        let event = match &wait {
            // Já respondido, ou a tarefa não espera mais.
            None if waiting => return Step::Done,
            Some(_) if !waiting => "question",
            None if !flag(config, event) => return Step::Done,
            _ => event,
        };
        let notice = Notice { event, brief: &brief, wait: wait.map(|wait| (change, wait)) };
        self.deliver(ctx, config, &notice, change["seq"].as_u64().unwrap_or_default(), until, retry)
    }

    /// Manda o aviso, com as tentativas que faltam. As que não cabem neste lote ficam para o próximo.
    fn deliver(&self, ctx: &Context, config: &Map<String, Value>, notice: &Notice, seq: u64, until: Instant, retry: &mut Option<Retry>) -> Step {
        let now = Instant::now();
        let mut state = retry.take().filter(|r| r.seq == seq).unwrap_or(Retry { seq, failed: 0, since: now, at: now });
        loop {
            if state.at > until || Instant::now() >= until {
                *retry = Some(state);
                return Step::Later;
            }
            let pause = state.at.saturating_duration_since(Instant::now());
            std::thread::sleep(pause);
            if !pause.is_zero() && notice.answered(ctx) {
                return Step::Done;
            }
            let Err(refused) = post(ctx, config, notice) else { return Step::Done };
            let next = refused.again.and_then(|asked| Some(Instant::now() + asked.max(*self.pace.delays.get(state.failed)?)));
            match next.filter(|next| next.duration_since(state.since) < self.pace.notice) {
                Some(next) => {
                    state.failed += 1;
                    state.at = next;
                }
                None => {
                    ctx.warn(format!("aviso da tarefa {} não saiu: {}", notice.brief["id"].as_str().unwrap_or_default(), refused.why));
                    return Step::Done;
                }
            }
        }
    }
}

/// A tarefa que falhou já voltou a trabalhar: agora, ou numa mudança seguinte do mesmo lote.
fn back(brief: &Value, task: &str, after: &[Value]) -> bool {
    let works = |status: &Value| matches!(status.as_str(), Some("queued" | "running" | "waiting" | "blocked"));
    works(&brief["status"]) || after.iter().any(|c| c["task_id"] == task && works(&c["to_status"]))
}

/// O aviso de exemplo do **Testar conexão**.
fn sample() -> Value {
    json!({
        "id": "00000000-0000-0000-0000-000000000000", "agent": "claude_code", "agent_label": "Claude Code", "title": "teste", "role": "teste",
        "prompt": "Teste do webhook do agent-vision", "cwd": "/", "cost_usd": 0.01,
        "summary": "Se você está lendo isto, o webhook funciona.", "branch": null, "failure": null, "labels": [], "parent_id": null,
    })
}

impl Plugin for Webhook {
    fn extension(&self, ctx: &Context, method: &str, params: &Value) -> Option<Result<Value, Error>> {
        Some(match method {
            "changes" => Ok(self.changes(ctx, params)),
            // Ligado sem um endereço que sirva, os avisos sumiriam sem ninguém saber.
            "config/check" => match params["config"].as_object() {
                Some(config) if flag(config, "enabled") => address(config).map(|_| json!({})).map_err(invalid),
                _ => Ok(json!({})),
            },
            "account/test" => {
                let config = params["config"].as_object().cloned().unwrap_or_else(|| ctx.config());
                address(&config).map_err(invalid).and_then(|_| {
                    post(ctx, &config, &Notice { event: "completed", brief: &sample(), wait: None }).map_err(|refused| Error::new(refused.why))?;
                    Ok(json!({ "account": null, "note": "Mandei um aviso de exemplo." }))
                })
            }
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests;
