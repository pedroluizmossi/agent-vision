//! Recebe o JSON dos hooks das CLIs, extrai somente identidade e diretório e notifica o daemon
//! local. Prazo curto, sem stdout e sem iniciar o daemon: uma falha não altera o turno do agent.

use std::io::Read;
use std::net::SocketAddr;
use std::path::Path;
use std::time::Duration;

use av_core::AgentKind;
use av_core::cli_hooks::{SessionHook, SessionSignal};

#[derive(Clone, Copy, clap::ValueEnum)]
pub enum Event {
    Start,
    Prompt,
    Stop,
    End,
}

#[derive(serde::Deserialize)]
struct HookInput {
    session_id: String,
    cwd: Option<String>,
    source: Option<String>,
}

pub async fn forward(addr: &str, agent: AgentKind, event: Event, db: &Path) {
    if std::env::var_os(av_core::adapters::TASK_ENV).is_some() {
        return;
    }
    let Ok(addr) = addr.parse::<SocketAddr>() else { return };
    if !addr.ip().is_loopback() {
        return;
    }
    let Ok(input) = serde_json::from_reader::<_, HookInput>(std::io::stdin().lock().take(1024 * 1024)) else { return };
    // Claude Code e Codex também enviam SessionStart no meio de um turno ao compactar.
    if matches!(event, Event::Start) && input.source.as_deref() == Some("compact") {
        return;
    }
    let Some(cwd) = input.cwd.or_else(|| std::env::current_dir().ok()?.into_os_string().into_string().ok()) else { return };
    let Ok(Some(token)) = av_daemon::token::read(db) else { return };
    let Ok(client) = reqwest::Client::builder()
        .timeout(Duration::from_millis(400))
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .build()
    else { return };
    let event = match event {
        Event::Start => SessionHook::Start,
        Event::Prompt => SessionHook::Prompt,
        Event::Stop => SessionHook::Stop,
        Event::End => SessionHook::End,
    };
    let signal = SessionSignal { agent, event, session_id: input.session_id, cwd };
    let _ = client.post(format!("http://{addr}/api/sessions/hook")).bearer_auth(token).json(&signal).send().await;
}
