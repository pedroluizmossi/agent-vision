//! Recebe o JSON dos hooks das CLIs, extrai somente identidade, diretório e, no `stop`, quantos subagents
//! seguem em segundo plano (só a contagem), e notifica o daemon local. Prazo curto, sem stdout (fora o `{}` que o
//! Antigravity espera) e sem iniciar o daemon: uma falha não altera o turno do agent.

use std::io::Read;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::path::Path;
use std::time::Duration;

use av_core::AgentKind;
use av_core::cli_hooks::{BACKGROUND_LIMIT, SessionHook, SessionSignal};

#[derive(Clone, Copy, clap::ValueEnum)]
pub enum Event {
    Start,
    Prompt,
    Stop,
    End,
}

#[derive(serde::Deserialize)]
struct HookInput {
    #[serde(alias = "conversationId")]
    session_id: String,
    /// No Antigravity, a conversa de quem a abriu: num subagent, outra que não a dele.
    #[serde(rename = "rootConversationId")]
    root: Option<String>,
    cwd: Option<String>,
    source: Option<String>,
    /// Qualquer JSON: um formato diferente do esperado só zera a contagem.
    #[serde(default)]
    background_tasks: serde_json::Value,
}

impl HookInput {
    /// O sinal é de um subagent, que não é uma sessão do terminal: só o Antigravity chama os hooks nele.
    fn child(&self) -> bool {
        self.root.as_ref().is_some_and(|root| !root.is_empty() && *root != self.session_id)
    }

    /// Quantos subagents ainda rodam. Comandos em segundo plano (`shell`) e os demais tipos não contam.
    fn background_subagents(&self) -> Option<u32> {
        let tasks = self.background_tasks.as_array()?;
        let running = tasks.iter().filter(|task| task["type"] == "subagent" && task["status"] == "running").count();
        (running > 0).then(|| u32::try_from(running).unwrap_or(u32::MAX).min(BACKGROUND_LIMIT))
    }
}

/// Para onde mandar o sinal: só um daemon desta máquina. O que ouve em todos os endereços (`0.0.0.0`) atende no local.
fn local_daemon(addr: &str) -> Option<SocketAddr> {
    let port = |port: &str| port.parse::<u16>().ok();
    let addr = match addr.rsplit_once(':') {
        Some((host, p)) if host.eq_ignore_ascii_case("localhost") => SocketAddr::from((Ipv4Addr::LOCALHOST, port(p)?)),
        _ => addr.parse().ok()?,
    };
    match addr.ip() {
        ip if ip.is_loopback() => Some(addr),
        IpAddr::V4(ip) if ip.is_unspecified() => Some(SocketAddr::from((Ipv4Addr::LOCALHOST, addr.port()))),
        IpAddr::V6(ip) if ip.is_unspecified() => Some(SocketAddr::from((Ipv6Addr::LOCALHOST, addr.port()))),
        _ => None,
    }
}

pub async fn forward(addr: &str, agent: AgentKind, event: Event, db: &Path) {
    if agent == AgentKind::Agy {
        println!("{{}}");
    }
    if std::env::var_os(av_core::adapters::TASK_ENV).is_some() {
        return;
    }
    let Some(addr) = local_daemon(addr) else { return };
    let Ok(input) = serde_json::from_reader::<_, HookInput>(std::io::stdin().lock().take(1024 * 1024)) else { return };
    if input.child() {
        return;
    }
    // Claude Code e Codex também enviam SessionStart no meio de um turno ao compactar.
    if matches!(event, Event::Start) && input.source.as_deref() == Some("compact") {
        return;
    }
    let background_subagents = if matches!(event, Event::Stop) { input.background_subagents() } else { None };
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
    let signal = SessionSignal { agent, event, session_id: input.session_id, cwd, background_subagents };
    let _ = client.post(format!("http://{addr}/api/sessions/hook")).bearer_auth(token).json(&signal).send().await;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn count(json: &str) -> Option<u32> {
        serde_json::from_str::<HookInput>(json).expect("o sinal não pode ser descartado").background_subagents()
    }

    fn tasks(tasks: &str) -> Option<u32> {
        count(&format!(r#"{{"session_id":"s","cwd":"/p","background_tasks":{tasks}}}"#))
    }

    #[test]
    fn o_sinal_acha_o_daemon_que_ouve_em_todos_os_enderecos() {
        let to = |addr: &str| local_daemon(addr).map(|a| a.to_string());
        assert_eq!(to("127.0.0.1:7317").as_deref(), Some("127.0.0.1:7317"));
        assert_eq!(to("0.0.0.0:7317").as_deref(), Some("127.0.0.1:7317"));
        assert_eq!(to("[::]:7317").as_deref(), Some("[::1]:7317"));
        assert_eq!(to("localhost:80").as_deref(), Some("127.0.0.1:80"));
        for away in ["192.168.0.2:7317", "exemplo.com:7317", "localhost", "localhost:x", ""] {
            assert_eq!(to(away), None, "{away}");
        }
    }

    #[test]
    fn stop_real_do_claude_code() {
        // Claude Code 2.1.332, `-p`: as chaves e as listas vêm do registro dos hooks.
        let stop = |tasks: &str| format!(
            r#"{{"session_id":"ecc0414c-5baf-4bf0-b8b1-b24f4bc66709","transcript_path":"/t.jsonl","cwd":"/p","prompt_id":"p",
                "permission_mode":"default","effort":{{"level":"high"}},"hook_event_name":"Stop","stop_hook_active":false,
                "last_assistant_message":"OK","background_tasks":{tasks},"session_crons":[]}}"#
        );
        let running = r#"[{"id":"ac441a6c6980b1fec","type":"subagent","status":"running",
            "description":"Run sleep 20 and reply DONE","agent_type":"general-purpose"}]"#;
        assert_eq!(count(&stop(running)), Some(1));
        assert_eq!(count(&stop("[]")), None);
        let shell = r#"[{"id":"bdgr8zuc0","type":"shell","status":"running","description":"Run sleep 30 in background",
            "command":"sleep 30"}]"#;
        assert_eq!(count(&stop(shell)), None);
    }

    #[test]
    fn conta_so_subagent_rodando() {
        assert_eq!(tasks(r#"[{"type":"subagent","status":"running"},{"type":"subagent","status":"completed"},
            {"type":"shell","status":"running"},{"type":"subagent","status":"running"}]"#), Some(2));
        let many = vec![r#"{"type":"subagent","status":"running"}"#; 1200].join(",");
        assert_eq!(tasks(&format!("[{many}]")), Some(BACKGROUND_LIMIT));
    }

    #[test]
    fn formato_inesperado_nao_descarta_o_sinal() {
        assert_eq!(count(r#"{"session_id":"s"}"#), None);
        for odd in ["null", "3", "true", r#""x""#, "{}", r#"{"type":"subagent","status":"running"}"#] {
            assert_eq!(tasks(odd), None, "{odd}");
        }
        assert_eq!(tasks(r#"[null, 1, "x", [], {}, {"type":7,"status":[]}, {"type":"subagent"},
            {"type":"subagent","status":"running"}]"#), Some(1));
    }

    #[test]
    fn hook_do_antigravity_traz_a_conversa_e_o_do_subagent_fica_de_fora() {
        // Campos do `agy` 1.6.4, na tela interativa.
        let read = |id: &str| serde_json::from_str::<HookInput>(&format!(
            r#"{{"conversationId":"{id}","rootConversationId":"c1","cwd":"/p","hookEventName":"Stop","fullyIdle":false,"error":""}}"#
        )).unwrap();
        let main = read("c1");
        assert_eq!((main.session_id.as_str(), main.cwd.as_deref(), main.child()), ("c1", Some("/p"), false));
        assert!(read("c2").child());
        assert!(!serde_json::from_str::<HookInput>(r#"{"session_id":"s","cwd":"/p"}"#).unwrap().child());
    }

    #[test]
    fn so_a_contagem_sai_no_sinal() {
        let signal = |background_subagents| serde_json::to_value(SessionSignal {
            agent: AgentKind::ClaudeCode, event: SessionHook::Stop, session_id: "s".into(), cwd: "/p".into(), background_subagents,
        }).unwrap();
        assert_eq!(signal(Some(2)), serde_json::json!({
            "agent": "claude_code", "event": "stop", "session_id": "s", "cwd": "/p", "background_subagents": 2,
        }));
        assert!(signal(None).get("background_subagents").is_none());
    }
}
