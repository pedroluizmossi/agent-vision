//! A tarefa aberta no terminal (ADR 0019): conversa, custo, troca de sessão e queda do daemon.

use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};

use av_core::{AgentKind, EventKind, Manager, Store, Task, TaskSpec, TaskStatus};

struct Setup { mgr: Manager, task: Task, root: tempfile::TempDir, file: PathBuf }

fn now() -> String { chrono::Utc::now().to_rfc3339() }

fn append(file: &Path, lines: &[String]) {
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(file).unwrap();
    for line in lines { writeln!(f, "{line}").unwrap(); }
}

/// Pergunta e resposta no formato do arquivo de sessão de cada CLI, com 10 tokens de saída.
fn exchange(agent: AgentKind, session: &str, ask: &str, answer: &str, total: u64) -> Vec<String> {
    let ts = now();
    match agent {
        AgentKind::ClaudeCode => vec![
            format!(r#"{{"type":"user","sessionId":"{session}","timestamp":"{ts}","message":{{"role":"user","content":"{ask}"}}}}"#),
            format!(r#"{{"type":"assistant","sessionId":"{session}","timestamp":"{ts}","message":{{"id":"{answer}","model":"claude-opus-5-5","content":[{{"type":"text","text":"{answer}"}}],"usage":{{"input_tokens":2,"output_tokens":10}}}}}}"#),
        ],
        AgentKind::Codex => vec![
            format!(r#"{{"type":"turn_context","timestamp":"{ts}","payload":{{"model":"gpt-5.5"}}}}"#),
            format!(r#"{{"type":"response_item","timestamp":"{ts}","payload":{{"type":"message","role":"user","content":[{{"type":"input_text","text":"{ask}"}}]}}}}"#),
            format!(r#"{{"type":"response_item","timestamp":"{ts}","payload":{{"type":"message","role":"assistant","content":[{{"type":"output_text","text":"{answer}"}}]}}}}"#),
            format!(r#"{{"type":"event_msg","timestamp":"{ts}","payload":{{"type":"token_count","info":{{"total_token_usage":{{"input_tokens":{total},"cached_input_tokens":0,"output_tokens":{total}}}}}}}}}"#),
        ],
        AgentKind::Omp => vec![
            format!(r#"{{"type":"message","timestamp":"{ts}","message":{{"role":"user","content":"{ask}"}}}}"#),
            format!(r#"{{"type":"message","timestamp":"{ts}","message":{{"role":"assistant","model":"m","provider":"p","content":[{{"type":"text","text":"{answer}"}}],"usage":{{"input":2,"output":10,"cacheRead":0,"cacheWrite":0,"cost":{{"total":0.01}}}}}}}}"#),
        ],
        AgentKind::Agy => vec![
            format!(r#"{{"step_index":0,"type":"USER_INPUT","status":"DONE","created_at":"{ts}","content":"<USER_REQUEST>\n{ask}\n</USER_REQUEST>"}}"#),
            format!(r#"{{"step_index":1,"type":"PLANNER_RESPONSE","status":"DONE","created_at":"{ts}","model":"m","input_tokens":2,"cache_read_tokens":0,"output_tokens":10,"content":"{answer}"}}"#),
        ],
    }
}

async fn setup(agent: AgentKind, store: Store) -> Setup {
    let root = tempfile::tempdir().unwrap();
    let bin = av_fake_cli::sh(&root.path().join("cli"), "cat >/dev/null\nexit 0");
    let id = "11111111-1111-1111-1111-111111111111";
    let file = match agent {
        AgentKind::ClaudeCode => root.path().join(format!(".claude/projects/-p/{id}.jsonl")),
        AgentKind::Codex => root.path().join(format!("codex/sessions/2026/11/29/rollout-x-{id}.jsonl")),
        AgentKind::Omp => root.path().join(format!("omp/sessions/-p/x_{id}.jsonl")),
        // A lista do Antigravity vem do banco dele: o teste abaixo não o cobre.
        AgentKind::Agy => root.path().join(format!("agy/brain/{id}/.system_generated/logs/transcript.jsonl")),
    };
    append(&file, &exchange(agent, id, "pergunta antiga", "resposta antiga", 1000));
    let mgr = Manager::with_binaries(store, HashMap::from([(agent, bin)])).unwrap();
    mgr.set_session_homes(av_core::sessions::Homes {
        claude: vec![root.path().join(".claude")], codex: root.path().join("codex"), omp: root.path().join("omp"), agy: root.path().join("agy"),
    });
    let spec: TaskSpec = serde_json::from_value(serde_json::json!({
        "agent": agent, "prompt": "oi", "cwd": root.path(), "autonomy": "full"
    })).unwrap();
    let task = mgr.continue_session(spec, id.into()).unwrap();
    for _ in 0..500 {
        if mgr.get_task(task.id).unwrap().status.is_settled() { break }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    let task = mgr.get_task(task.id).unwrap();
    assert!(task.status.is_settled());
    Setup { mgr, task, root, file }
}

fn texts(mgr: &Manager, task: &Task) -> Vec<String> {
    mgr.events(task.id, None).unwrap().into_iter().filter_map(|e| match e.kind {
        EventKind::Terminal { open } => Some(format!("terminal:{open}")),
        EventKind::UserMessage { text, .. } if text != "oi" => Some(format!("u:{text}")),
        EventKind::Message { text } => Some(format!("a:{text}")),
        _ => None,
    }).collect()
}

fn output(task: &Task) -> u64 { task.tokens.unwrap_or_default().output }

#[tokio::test(flavor = "multi_thread")]
async fn conversa_e_custo_acompanham_o_terminal_sem_repetir_nas_tres_clis() {
    for agent in [AgentKind::ClaudeCode, AgentKind::Codex, AgentKind::Omp] {
        let s = setup(agent, Store::in_memory().unwrap()).await;
        let id = s.task.session_id.clone().unwrap();
        let before = output(&s.task);
        s.mgr.begin_terminal_turn(s.task.id).unwrap().expect("turno");
        append(&s.file, &exchange(agent, &id, "p1", "r1", 1010));
        // Linha ainda sendo escrita: espera a próxima passada.
        std::fs::OpenOptions::new().append(true).open(&s.file).unwrap().write_all(b"{\"type\":").unwrap();
        assert!(s.mgr.sync_terminal_turn(s.task.id).await);
        assert!(s.mgr.sync_terminal_turn(s.task.id).await);
        let open = s.mgr.get_task(s.task.id).unwrap();
        assert_eq!(texts(&s.mgr, &s.task), ["terminal:true", "u:p1", "a:r1"], "{agent:?}");
        assert_eq!(output(&open) - before, 10, "{agent:?}: só o trecho novo, com o terminal aberto");
        assert_eq!(open.summary.as_deref(), Some("r1"));
        assert_eq!(open.status, TaskStatus::Running);

        std::fs::OpenOptions::new().append(true).open(&s.file).unwrap().write_all(b"\"nada\"}\n").unwrap();
        append(&s.file, &exchange(agent, &id, "p2", "r2", 1020));
        s.mgr.end_terminal_turn(s.task.id, Some(0), false).await;
        assert!(!s.mgr.sync_terminal_turn(s.task.id).await);
        let closed = s.mgr.get_task(s.task.id).unwrap();
        assert_eq!(texts(&s.mgr, &s.task), ["terminal:true", "u:p1", "a:r1", "u:p2", "a:r2", "terminal:false"], "{agent:?}");
        assert_eq!(output(&closed) - before, 20, "{agent:?}");
        assert_eq!(closed.summary.as_deref(), Some("r2"));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn clear_segue_a_sessao_nova_do_processo_e_ignora_as_outras() {
    let s = setup(AgentKind::ClaudeCode, Store::in_memory().unwrap()).await;
    let (claude, first) = (AgentKind::ClaudeCode, s.task.session_id.clone().unwrap());
    let home = s.root.path().join(".claude");
    let session = |id: &str| home.join(format!("projects/-p/{id}.jsonl"));
    let process = |id: &str| {
        std::fs::create_dir_all(home.join("sessions")).unwrap();
        std::fs::write(home.join("sessions/4242.json"), format!(r#"{{"pid":4242,"sessionId":"{id}"}}"#)).unwrap();
    };
    append(&session("antiga"), &exchange(claude, "antiga", "outra", "conversa", 0));
    s.mgr.begin_terminal_turn(s.task.id).unwrap().expect("turno");
    s.mgr.set_terminal_pid(s.task.id, 4242).await;
    append(&s.file, &exchange(claude, &first, "p1", "r1", 0));
    // Outra sessão do usuário na mesma pasta, e um `/resume` para uma conversa antiga: nenhuma é adotada.
    append(&session("vizinha"), &exchange(claude, "vizinha", "de fora", "de fora", 0));
    process("antiga");
    s.mgr.sync_terminal_turn(s.task.id).await;
    assert_eq!(s.mgr.get_task(s.task.id).unwrap().session_id.as_deref(), Some(first.as_str()));

    let mut lines = vec![format!(r#"{{"type":"user","sessionId":"nova","timestamp":"{}","message":{{"role":"user","content":"<command-name>/clear</command-name>"}}}}"#, now())];
    lines.extend(exchange(claude, "nova", "p2", "r2", 0));
    append(&session("nova"), &lines);
    process("nova");
    s.mgr.sync_terminal_turn(s.task.id).await;
    s.mgr.end_terminal_turn(s.task.id, Some(0), false).await;
    assert_eq!(s.mgr.get_task(s.task.id).unwrap().session_id.as_deref(), Some("nova"), "o chat continua na sessão nova");
    assert_eq!(texts(&s.mgr, &s.task), ["terminal:true", "u:p1", "a:r1", "u:p2", "a:r2", "terminal:false"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn daemon_que_cai_com_o_terminal_aberto_nao_vira_falha_nem_retoma_sozinho() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("av.db");
    let s = setup(AgentKind::ClaudeCode, Store::open(&db).unwrap()).await;
    s.mgr.begin_terminal_turn(s.task.id).unwrap().expect("turno");
    assert_eq!(s.mgr.get_task(s.task.id).unwrap().status, TaskStatus::Running);
    // O banco como a queda o deixa: outro daemon o abre sem que o turno tenha fechado.
    let crashed = dir.path().join("depois.db");
    for suffix in ["", "-wal"] {
        std::fs::copy(format!("{}{suffix}", db.display()), format!("{}{suffix}", crashed.display())).unwrap();
    }
    let again = Manager::with_binaries(Store::open(&crashed).unwrap(), HashMap::new()).unwrap();
    let task = again.get_task(s.task.id).unwrap();
    assert_eq!(task.status, TaskStatus::Completed);
    assert!(!task.interrupted);
    assert_eq!(texts(&again, &task), ["terminal:true", "terminal:false"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn mensagem_que_esperava_o_terminal_sai_na_subida_seguinte() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("av.db");
    let s = setup(AgentKind::ClaudeCode, Store::open(&db).unwrap()).await;
    s.mgr.begin_terminal_turn(s.task.id).unwrap().expect("turno");
    assert_eq!(s.mgr.queue_message(s.task.id, "depois".into(), Vec::new()).unwrap().queue.len(), 1);
    let crashed = dir.path().join("depois.db");
    for suffix in ["", "-wal"] {
        std::fs::copy(format!("{}{suffix}", db.display()), format!("{}{suffix}", crashed.display())).unwrap();
    }
    let bins = HashMap::from([(AgentKind::ClaudeCode, av_fake_cli::program(&s.root.path().join("cli")))]);
    let again = Manager::with_binaries(Store::open(&crashed).unwrap(), bins).unwrap();
    again.resume_scheduled().unwrap();
    for _ in 0..500 {
        if again.get_task(s.task.id).unwrap().status.is_settled() { break }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    let task = again.get_task(s.task.id).unwrap();
    // A CLI falsa sai sem responder: o que conta é o turno ter aberto com a mensagem.
    assert_eq!((task.turns, task.queue.len()), (3, 0));
    assert_eq!(texts(&again, &task), ["terminal:true", "terminal:false", "u:depois"]);
}
