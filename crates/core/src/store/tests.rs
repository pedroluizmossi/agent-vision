use super::*;
use rusqlite::params_from_iter;
use uuid::Uuid;

use crate::model::{HourActivity, Task, TaskEvent, TaskStatus, ToolUsage};

fn task(created: &str, agent: &str, model: Option<&str>, status: &str, cost: f64) -> Task {
    let started: DateTime<Utc> = created.parse().unwrap();
    serde_json::from_value(serde_json::json!({
        "id": Uuid::new_v4(),
        "agent": agent,
        "prompt": "p",
        "cwd": "/proj",
        "model": model,
        "status": status,
        "created_at": created,
        "started_at": created,
        "finished_at": (started + chrono::Duration::seconds(30)).to_rfc3339(),
        "exit_code": 0,
        "session_id": null,
        "cost_usd": cost,
        "summary": null,
        "retry_of": null,
    }))
    .unwrap()
}

#[test]
fn inicio_envia_so_os_campos_da_listagem() {
    let store = Store::in_memory().unwrap();
    let mut t = task("2026-01-01T00:00:00Z", "codex", None, "completed", 0.);
    t.spec.instructions = Some("contexto".repeat(500));
    t.summary = Some("resultado".repeat(500));
    t.meta.insert("bot.id".into(), "bot".into());
    t.meta.insert("externo.id".into(), "outro".into());
    store.save_task(&t).unwrap();
    let row = serde_json::to_value(&store.dashboard_tasks().unwrap()[0]).unwrap();
    assert_eq!(row["id"], t.id.to_string());
    assert_eq!(row["meta"], serde_json::json!({"bot.id": "bot"}));
    assert!(row["summary"].is_null());
    assert!(row.get("instructions").is_none());
    assert!(row.to_string().len() < serde_json::to_string(&t).unwrap().len() / 2);
}

#[test]
fn inicio_independe_da_pagina_e_considera_reenvios_antigos() {
    let store = Store::in_memory().unwrap();
    let antiga = |status| task("2026-01-01T00:00:00Z", "codex", None, status, 0.);
    let mut pergunta = antiga("completed");
    pergunta.asking = true;
    let falha = antiga("failed");
    let mut reenvio = antiga("completed");
    reenvio.retry_of = Some(falha.id);
    let mut chat = antiga("running");
    chat.spec.chat = true;
    let mut ajuda = antiga("running");
    ajuda.spec.chat = true;
    ajuda.spec.chat_kind = crate::model::ChatKind::Help;
    let espera = antiga("running");
    let revisao = antiga("review");
    let pendente = antiga("failed");
    for t in [&pergunta, &falha, &reenvio, &chat, &ajuda, &espera, &revisao, &pendente] {
        store.save_task(t).unwrap();
    }
    for _ in 0..60 {
        store.save_task(&task("2026-02-01T00:00:00Z", "codex", None, "completed", 0.)).unwrap();
    }
    let ids: Vec<_> = store.dashboard_tasks().unwrap().into_iter().map(|t| t.id).collect();
    assert_eq!(ids.len(), 10);
    for t in [pergunta, chat, espera, revisao, pendente] {
        assert!(ids.contains(&t.id));
    }
    for t in [ajuda, falha, reenvio] {
        assert!(!ids.contains(&t.id));
    }
}

#[test]
fn gravar_o_andamento_mantem_o_que_o_usuario_marcou() {
    let store = Store::in_memory().unwrap();
    let mut running = task("2026-11-24T10:00:00Z", "codex", None, "running", 0.0);
    store.save_task(&running).unwrap();
    let link = crate::model::WorkItemRef {
        provider: "jira".parse().unwrap(), id: "PROJ-1".into(), title: "Login".into(), url: "https://jira.example/PROJ-1".into(),
    };
    // O usuário anota enquanto o `Runner` segura uma cópia antiga da tarefa.
    let (annotated, changed) = store
        .update_task(running.id, |t| {
            t.pinned = true;
            t.notes = "decidir o nome".into();
            t.labels = vec!["bug".into()];
            t.spec.chat = true;
            t.meta.insert("workflow.step".into(), "revisar".into());
            t.spec.source = Some(link.clone());
            t.closed_at = Some(Utc::now());
            t.spec.related = vec![link.clone()];
            t.commented_at = Some(Utc::now());
            t.dismissed_plan = Some("a-4".into());
            true
        })
        .unwrap()
        .unwrap();
    assert!(changed && annotated.pinned);
    running.status = TaskStatus::Completed;
    running.cost_usd = Some(2.0);
    store.save_task_state(&mut running).unwrap();
    // A cópia de quem gravou volta com os campos do usuário, e o banco tem os dois lados.
    assert!(running.pinned && running.spec.chat);
    let stored = store.get_task(running.id).unwrap().unwrap();
    assert_eq!(stored.status, TaskStatus::Completed);
    assert_eq!(stored.cost_usd, Some(2.0));
    assert_eq!(stored.notes, "decidir o nome");
    assert_eq!(stored.labels, vec!["bug".to_owned()]);
    assert_eq!(stored.meta.get("workflow.step").map(String::as_str), Some("revisar"));
    assert_eq!(running.meta, stored.meta);
    assert_eq!(stored.spec.related, vec![link.clone()]);
    assert!(stored.commented_at.is_some());
    assert_eq!(stored.dismissed_plan.as_deref(), Some("a-4"));
    assert_eq!(stored.spec.source, Some(link));
    // Pedido durante o turno: vale porque ele acabou em `completed`.
    assert!(stored.closed_at.is_some() && running.closed_at == stored.closed_at);
    // Um turno novo reabre, e o fim dele não fecha de novo.
    running.status = TaskStatus::Queued;
    store.save_task_state(&mut running).unwrap();
    assert!(running.closed_at.is_none());
    running.status = TaskStatus::Completed;
    store.save_task_state(&mut running).unwrap();
    assert!(store.get_task(running.id).unwrap().unwrap().closed_at.is_none());
}

#[test]
fn pedido_de_concluir_so_vale_se_o_turno_acabar_bem_e_sem_worktree() {
    use TaskStatus::*;
    for (before, after, keeps) in [
        (Running, Completed, true), (Running, Waiting, true), (Waiting, Queued, true), (Running, Failed, false),
        (Running, Cancelled, false), (Running, Review, false), (Review, Completed, true), (Failed, Failed, true),
        (Completed, Queued, false), (Cancelled, Running, false),
    ] {
        assert_eq!(Task::keeps_closed(before, after), keeps, "{before:?} -> {after:?}");
    }
    let store = Store::in_memory().unwrap();
    for (end, keeps) in [(Completed, true), (Failed, false), (Cancelled, false)] {
        let mut t = task("2026-11-24T10:00:00Z", "codex", None, "running", 0.0);
        store.save_task(&t).unwrap();
        store.update_task(t.id, |t| { t.closed_at = Some(Utc::now()); true }).unwrap();
        store.close_turn(&mut t, end, None, None).unwrap();
        assert_eq!(store.get_task(t.id).unwrap().unwrap().closed_at.is_some(), keeps, "{end:?}");
    }
}

#[test]
fn anotar_nao_volta_o_estado_da_tarefa_para_tras() {
    let store = Store::in_memory().unwrap();
    let mut t = task("2026-11-24T10:00:00Z", "codex", None, "running", 0.0);
    store.save_task(&t).unwrap();
    // A tarefa termina depois de alguém ter lido a cópia "running"; a anotação parte do banco.
    t.status = TaskStatus::Completed;
    store.save_task_state(&mut t).unwrap();
    let (after, _) = store.update_task(t.id, |t| !std::mem::replace(&mut t.pinned, true)).unwrap().unwrap();
    assert_eq!(after.status, TaskStatus::Completed);
    assert_eq!(store.task_counts(&StoreFilter::default()).unwrap().running, 0);
    // `false` não grava; tarefa que não existe devolve `None`.
    let (same, changed) = store.update_task(t.id, |t| { t.notes = "x".into(); false }).unwrap().unwrap();
    assert!(!changed && same.notes == "x");
    assert_eq!(store.get_task(t.id).unwrap().unwrap().notes, "");
    assert!(store.update_task(Uuid::new_v4(), |_| true).unwrap().is_none());
}

#[test]
fn compactar_devolve_o_espaco_das_tarefas_apagadas() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("agent-vision.db");
    // Um banco de antes do `auto_vacuum`: o primeiro `compact` o reescreve.
    {
        let conn = Connection::open(&path).unwrap();
        conn.execute_batch("PRAGMA auto_vacuum = NONE; CREATE TABLE antiga (x); DROP TABLE antiga;").unwrap();
    }
    let store = Store::open(&path).unwrap();
    let fill = || {
        let t = task("2026-11-24T10:00:00Z", "codex", None, "completed", 0.0);
        store.save_task(&t).unwrap();
        let events: Vec<TaskEvent> = (1..=400)
            .map(|seq| TaskEvent {
                task_id: t.id,
                seq,
                ts: Utc::now(),
                kind: crate::model::EventKind::Message { text: "texto ".repeat(200) },
            })
            .collect();
        store.append_events(&events).unwrap();
        t.id
    };
    for round in 0..2 {
        let id = fill();
        // O tamanho em páginas: até o checkpoint, o que foi gravado ainda está no WAL.
        let full = store.size_bytes().unwrap();
        store.delete_task(id).unwrap();
        let freed = store.compact().unwrap();
        let after = std::fs::metadata(&path).unwrap().len();
        assert_eq!(after, store.size_bytes().unwrap());
        assert!(freed > 0 && after < full / 2, "rodada {round}: {full} -> {after} ({freed} liberados)");
    }
    let mode: i64 = store.conn().query_row("PRAGMA auto_vacuum", [], |r| r.get(0)).unwrap();
    assert_eq!(mode, 2);
}

#[test]
fn um_banco_so_abre_em_um_processo_por_vez() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("agent-vision.db");
    let first = Store::open(&path).unwrap();
    let t = task("2026-11-24T10:00:00Z", "codex", None, "running", 0.0);
    first.save_task(&t).unwrap();
    let err = Store::open(&path).err().expect("o segundo não pode abrir").to_string();
    assert!(err.contains("já está em uso"), "{err}");
    // Quem ficou de fora não mexeu em nada, e a trava sai junto com o primeiro.
    assert_eq!(first.get_task(t.id).unwrap().unwrap().status, TaskStatus::Running);
    drop(first);
    Store::open(&path).unwrap();
}

// Só no Unix: o filho do `fork` herda o descritor da trava POSIX (`fcntl`); no Windows a trava é outra (`lock_db`).
#[cfg(unix)]
#[test]
fn trava_sai_com_o_store_mesmo_com_um_filho_criado_enquanto_ele_estava_aberto() {
    use std::io::Read;
    use std::os::fd::AsRawFd;
    use std::os::unix::process::CommandExt;

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("agent-vision.db");
    let first = Store::open(&path).unwrap();
    // O `pre_exec` obriga o `fork`: o filho fica com cópias dos descritores do processo, o da
    // trava inclusive, até o `exec`. Ele avisa pelo cano que já existe e segura as cópias um tempo.
    let (mut forked, signal) = std::io::pipe().unwrap();
    let fd = signal.as_raw_fd();
    let mut cmd = std::process::Command::new("/bin/sh");
    cmd.args(["-c", "exit 0"]);
    // SAFETY: entre o `fork` e o `exec` o filho só chama `write` e `nanosleep`.
    unsafe {
        cmd.pre_exec(move || {
            libc::write(fd, b"x".as_ptr().cast(), 1);
            std::thread::sleep(Duration::from_millis(1500));
            Ok(())
        });
    }
    let child = std::thread::spawn(move || cmd.status().unwrap());
    forked.read_exact(&mut [0u8]).unwrap();
    drop(first);
    // Com o filho ainda antes do `exec`, o próximo já abre.
    Store::open(&path).expect("a trava saiu junto com o primeiro");
    assert!(child.join().unwrap().success());
    drop(signal);
}

#[test]
fn sessao_da_tarefa_e_as_descendentes_dela_apontam_para_a_tarefa() {
    let store = Store::in_memory().unwrap();
    let with_session = |created: &str, session: &str| {
        let mut t = task(created, "omp", None, "completed", 0.0);
        t.session_id = Some(session.into());
        store.save_task(&t).unwrap();
        t.id.to_string()
    };
    let first = with_session("2026-11-24T10:00:00Z", "s-tarefa");
    // Uma continuação da mesma sessão: a mais recente fica com ela.
    let later = with_session("2026-11-24T11:00:00Z", "s-tarefa");
    let other = with_session("2026-11-24T09:00:00Z", "s-outra");
    let file = |parent: Option<&str>, root: Option<&str>| SessionFile {
        parent: parent.map(str::to_owned),
        root: root.map(str::to_owned),
        ..session_file()
    };
    let save = |id: &str, f: SessionFile| {
        store.save_session_chunk(AgentKind::Omp, id, None, None, &f, true, &Default::default(), &[]).unwrap();
    };
    save("s-tarefa", file(None, None));
    save("filho", file(Some("s-tarefa"), Some("s-tarefa")));
    save("neto", file(Some("filho"), Some("s-tarefa")));
    save("solta", file(None, None));
    save("filho-solto", file(Some("solta"), Some("solta")));

    let owners = store.session_task_ids().unwrap();
    assert_ne!(first, later);
    assert_eq!(owners.get("s-tarefa"), Some(&later));
    assert_eq!(owners.get("filho"), Some(&later));
    assert_eq!(owners.get("neto"), Some(&later));
    assert_eq!(owners.get("s-outra"), Some(&other));
    assert_eq!((owners.get("solta"), owners.get("filho-solto")), (None, None));

    // Cada filha acha a tarefa por um índice, e não comparando com todas.
    let conn = store.read();
    let plan: Vec<String> = conn
        .prepare(&format!("EXPLAIN QUERY PLAN {}", sessions::SESSION_OWNERS))
        .unwrap()
        .query_map([], |r| r.get(3))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert!(plan.iter().any(|step| step.starts_with("SEARCH")), "{plan:?}");
}

#[test]
fn atividade_por_hora_usa_o_fuso_e_o_dia_da_semana() {
    let store = Store::in_memory().unwrap();
    // 2026-11-24 é terça; 02:30 UTC é segunda 23:30 em UTC-3.
    store.save_task(&task("2026-11-24T02:30:00Z", "codex", None, "completed", 0.0)).unwrap();
    store.save_task(&task("2026-11-24T02:50:00Z", "codex", None, "completed", 0.0)).unwrap();
    store.save_task(&task("2026-11-24T15:00:00Z", "codex", None, "completed", 0.0)).unwrap();
    let rows = store.task_hours("2026-11-20T00:00:00Z".parse().unwrap(), -180).unwrap();
    assert_eq!(rows, vec![
        HourActivity { weekday: 1, hour: 23, count: 2 },
        HourActivity { weekday: 2, hour: 12, count: 1 },
    ]);
}

#[test]
fn tarefas_mais_caras_somam_o_equivalente_em_api() {
    let store = Store::in_memory().unwrap();
    store.save_task(&task("2026-11-24T10:00:00Z", "codex", None, "completed", 1.0)).unwrap();
    let mut plan = task("2026-11-24T11:00:00Z", "claude_code", None, "completed", 0.0);
    plan.api_equivalent_usd = Some(3.0);
    store.save_task(&plan).unwrap();
    store.save_task(&task("2026-11-24T12:00:00Z", "codex", None, "completed", 0.0)).unwrap();
    store.save_task(&task("2026-10-01T12:00:00Z", "codex", None, "completed", 9.0)).unwrap();
    let top = store.costliest_tasks("2026-11-20T00:00:00Z".parse().unwrap(), 5).unwrap();
    assert_eq!(top.iter().map(|t| t.id).collect::<Vec<_>>(), vec![plan.id, top[1].id]);
    assert_eq!(top.len(), 2);
    assert_eq!(top[1].cost_usd, Some(1.0));
}

fn event(task: &Task, seq: u64, kind: serde_json::Value) -> TaskEvent {
    let mut value = kind;
    value["task_id"] = serde_json::json!(task.id);
    value["seq"] = serde_json::json!(seq);
    value["ts"] = serde_json::json!("2026-11-24T00:00:00Z");
    serde_json::from_value(value).unwrap()
}

#[test]
fn ultimo_evento_do_tipo_le_so_o_mais_recente() {
    let store = Store::in_memory().unwrap();
    let t = task("2026-11-24T10:00:00Z", "claude_code", None, "running", 0.0);
    store.save_task(&t).unwrap();
    assert!(store.last_event_of_type(t.id, "terminal").unwrap().is_none());
    store.append_event(&event(&t, 1, serde_json::json!({"type": "terminal", "open": true}))).unwrap();
    store.append_event(&event(&t, 2, serde_json::json!({"type": "terminal", "open": false}))).unwrap();
    store.append_event(&event(&t, 3, serde_json::json!({"type": "message", "text": "depois"}))).unwrap();
    let last = store.last_event_of_type(t.id, "terminal").unwrap().unwrap();
    assert_eq!((last.seq, last.kind), (2, crate::model::EventKind::Terminal { open: false }));
}

#[test]
fn agent_do_banco_so_pelo_nome_serializado() {
    for agent in AgentKind::ALL {
        assert_eq!(agent_of(serde_json::to_value(agent).unwrap().as_str().unwrap()), Some(agent));
    }
    // Os apelidos do `FromStr` não valem no banco, como no serde.
    assert_eq!((agent_of("claude"), agent_of("Codex"), agent_of("gemini")), (None, None, None));
}

#[test]
fn periodo_das_tarefas_usa_o_indice_de_criacao() {
    let store = Store::in_memory().unwrap();
    // O texto gravado e o parâmetro têm o mesmo formato, então a ordem do texto é a do tempo.
    let t = task("2026-11-24T10:00:00.5Z", "codex", None, "completed", 1.0);
    store.save_task(&t).unwrap();
    for (since, hits) in [("2026-11-24T10:00:00Z", 1), ("2026-11-24T10:00:00.5Z", 1), ("2026-11-24T10:00:00.501Z", 0)] {
        assert_eq!(store.costliest_tasks(since.parse().unwrap(), 5).unwrap().len(), hits, "{since}");
    }
    let plan: String = store
        .read()
        .query_row("EXPLAIN QUERY PLAN SELECT data FROM tasks WHERE created_at >= ?1", ["x"], |r| r.get(3))
        .unwrap();
    assert!(plan.contains("tasks_created"), "{plan}");
}

#[test]
fn inicio_usa_indices_sem_varrer_o_historico() {
    let store = Store::in_memory().unwrap();
    let conn = store.read();
    let mut stmt = conn.prepare(&format!("EXPLAIN QUERY PLAN {}", Store::dashboard_sql())).unwrap();
    let plan = stmt.query_map([], |row| row.get::<_, String>(3)).unwrap()
        .collect::<rusqlite::Result<Vec<_>>>().unwrap();
    for name in ["tasks_asking", "tasks_retry", "tasks_recent_all"] {
        assert!(plan.iter().any(|step| step.contains(name)), "{name}: {plan:?}");
    }
    assert!(!plan.iter().any(|step| step == "SCAN tasks"), "{plan:?}");
}

#[test]
fn busca_atualiza_evento_substituido_ao_reabrir_banco_antigo() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("antigo.db");
    let t = task("2026-01-01T00:00:00Z", "codex", None, "running", 0.);
    let msg = |text| event(&t, 1, serde_json::json!({"type":"message", "text":text}));
    {
        let store = Store::open(&path).unwrap();
        store.save_task(&t).unwrap();
        store.append_event(&msg("antigo")).unwrap();
        store.conn().execute_batch(
            "DROP TRIGGER search_event_replace;
                 DROP TRIGGER search_event_insert;
                 CREATE TRIGGER search_event_insert AFTER INSERT ON events BEGIN
                    SELECT RAISE(ABORT, 'gatilho antigo');
                 END;"
        ).unwrap();
    }
    let store = Store::open(&path).unwrap();
    assert_eq!(store.search("antigo", 5).unwrap().len(), 1);
    store.append_event(&msg("novo")).unwrap();
    assert!(store.search("antigo", 5).unwrap().is_empty());
    assert_eq!(store.search("novo", 5).unwrap()[0].hits.len(), 1);
    drop(store);
    let store = Store::open(&path).unwrap();
    store.append_event(&event(&t, 1, serde_json::json!({"type":"status", "status":"running"}))).unwrap();
    assert!(store.search("novo", 5).unwrap().is_empty());
}

#[test]
fn indice_da_busca_so_regrava_a_tarefa_quando_o_texto_muda() {
    let row = |store: &Store, t: &Task| -> i64 {
        store.read().query_row("SELECT rowid FROM search WHERE task_id = ?1 AND seq = 0", [t.id.to_string()], |r| r.get(0)).unwrap()
    };
    // Um evento depois de cada gravação: sem ele, a linha regravada receberia o mesmo `rowid`.
    let check = |store: &Store, t: &mut Task, seq: u64| {
        store.append_event(&event(t, seq, serde_json::json!({"type":"message", "text":"no meio"}))).unwrap();
        let before = row(store, t);
        t.cost_usd = Some(seq as f64);
        t.status = TaskStatus::Completed;
        store.save_task(t).unwrap();
        assert_eq!(row(store, t), before, "o texto não mudou");
        t.summary = Some(format!("resposta{seq}"));
        store.save_task(t).unwrap();
        assert_ne!(row(store, t), before, "o texto mudou");
        assert_eq!(store.search(&format!("resposta{seq}"), 5).unwrap().len(), 1);
    };
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("av.db");
    let mut t = task("2026-01-01T00:00:00Z", "codex", None, "running", 0.);
    {
        let store = Store::open(&path).unwrap();
        store.save_task(&t).unwrap();
        check(&store, &mut t, 1);
        // O gatilho dos bancos de antes da condição.
        store.conn().execute_batch(
            "DROP TRIGGER search_task_update;
             CREATE TRIGGER search_task_update AFTER UPDATE OF data ON tasks BEGIN
                DELETE FROM search WHERE task_id = OLD.id AND seq = 0;
                INSERT INTO search (task_id, seq, kind, text) VALUES (NEW.id, 0, 'task', json_extract(NEW.data, '$.prompt'));
             END;"
        ).unwrap();
    }
    for seq in 2..4 {
        let store = Store::open(&path).unwrap();
        check(&store, &mut t, seq);
        assert!(store.search(&format!("resposta{}", seq - 1), 5).unwrap().is_empty(), "o texto antigo sai do índice");
    }
}

#[test]
fn a_busca_nao_refaz_a_consulta_para_cada_trecho() {
    let store = Store::in_memory().unwrap();
    let conn = store.conn();
    let plan = |sql: &str, args: Vec<rusqlite::types::Value>| -> Vec<String> {
        let mut stmt = conn.prepare(&format!("EXPLAIN QUERY PLAN {sql}")).unwrap();
        stmt.query_map(rusqlite::params_from_iter(args), |r| r.get::<_, String>(3)).unwrap().map(Result::unwrap).filter(|step| step.contains("VIRTUAL TABLE")).collect()
    };
    let (sql, args) = search::search_sql("\"co\"*".into(), &StoreFilter::default(), &Default::default());
    // O `=` no índice é a linha procurada pelo `rowid`, que com o `MATCH` refaz a busca inteira.
    let good = plan(&sql, args.clone());
    assert!(good.len() == 2 && good.iter().all(|step| !step.contains('=')), "{good:?}");
    let bad = plan(&sql.replace("FROM search s CROSS JOIN best ON", "FROM best CROSS JOIN search s ON"), args);
    assert!(bad.iter().any(|step| step.contains('=')), "o teste não vê mais a diferença: {bad:?}");
}

#[test]
fn busca_mostra_todas_as_tarefas_mesmo_com_uma_que_repete_o_termo() {
    let store = Store::in_memory().unwrap();
    let noisy = task("2026-01-01T00:00:00Z", "codex", None, "running", 0.);
    store.save_task(&noisy).unwrap();
    let events: Vec<_> = (1..=600).map(|seq| event(&noisy, seq, serde_json::json!({"type":"message", "text":"deploy"}))).collect();
    store.append_events(&events).unwrap();
    for i in 0..4 {
        let mut t = task("2026-01-02T00:00:00Z", "claude_code", None, "running", 0.);
        t.spec.prompt = format!("tarefa {i}: um pedido comprido, sobre várias partes do projeto, que cita o deploy uma vez só");
        store.save_task(&t).unwrap();
    }
    let found = store.search("deploy", 20).unwrap();
    assert_eq!(found.len(), 5);
    assert_eq!((found[0].task.id, found[0].hits.len()), (noisy.id, 3), "a que mais casa vem primeiro, com até 3 trechos");
    assert!(found[4].hits[0].snippet.contains("\u{2}deploy\u{3}"));
    // O filtro vale antes do limite.
    let only = StoreFilter { agent: Some(AgentKind::ClaudeCode), ..Default::default() };
    assert_eq!(store.search_in("deploy", 20, &only, &Default::default()).unwrap().len(), 4);
}

#[test]
fn busca_acha_o_escrito_e_o_citado_e_ignora_o_resto_das_partes() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("av.db");
    let t = task("2026-01-01T00:00:00Z", "codex", None, "running", 0.);
    let said = |seq, text: &str, parts: serde_json::Value| event(&t, seq, serde_json::json!({"type":"user_message", "text":text, "parts":parts}));
    let commands = serde_json::json!({"type":"commands", "results":[{"command":"ls", "cwd":"/p", "status":"succeeded", "exit_code":0, "output":"vazamento", "truncated":false}]});
    let issue = serde_json::json!({"type":"reference", "kind":"item", "label":"#319 Painel", "text":"vazamento", "url":"https://github.com/a/b/issues/319"});
    {
        // O gatilho de um banco de antes das partes é trocado ao abrir.
        let store = Store::open(&path).unwrap();
        store.save_task(&t).unwrap();
        store.conn().execute_batch(
            "DROP TRIGGER search_event_insert;
             CREATE TRIGGER search_event_insert AFTER INSERT ON events BEGIN
                INSERT INTO search (task_id, seq, kind, text) VALUES (NEW.task_id, NEW.seq, 'user_message', json_extract(NEW.data, '$.text'));
             END;"
        ).unwrap();
    }
    let store = Store::open(&path).unwrap();
    store.append_event(&said(1, "ação pedida", serde_json::json!([commands]))).unwrap();
    store.append_event(&said(2, "", serde_json::json!([commands]))).unwrap();
    store.append_event(&said(3, "arrume o painel", serde_json::json!([issue]))).unwrap();
    assert!(store.search("vazamento", 5).unwrap().is_empty());
    let found = store.search("acao pedida", 5).unwrap();
    assert_eq!(found[0].hits[0].snippet, "\u{2}ação\u{3} \u{2}pedida\u{3}");
    let asked = |text: &str, origin: &str| store.search_in(text, 5, &Default::default(), &origin.parse().unwrap()).unwrap();
    assert_eq!((asked("painel", "").len(), asked("painel", "user,unknown").len(), asked("painel", "user").len()), (1, 1, 0));
    let hit = |text: &str| { let hits = store.search(text, 5).unwrap().remove(0).hits; assert_eq!(hits.len(), 1, "{hits:?}"); (hits[0].seq, hits[0].kind.clone(), hits[0].cited) };
    assert_eq!(hit("#319"), (3, "user_message".into(), true));
    assert_eq!(hit("painel"), (3, "user_message".into(), false), "pelos dois lados, vale o escrito");
}

#[test]
fn busca_entre_aspas_acha_a_frase_na_ordem() {
    let store = Store::in_memory().unwrap();
    for prompt in ["erro de login na tela", "o login deu erro de rede", "tela de loginhos com erro"] {
        let mut t = task("2026-11-24T10:00:00Z", "codex", None, "completed", 0.0);
        t.spec.prompt = prompt.into();
        store.save_task(&t).unwrap();
    }
    let found = |query: &str| store.search(query, 10).unwrap().len();
    assert_eq!((found("erro login"), found("\"erro de login\""), found("\"login\" erro")), (3, 1, 2));
    // Aspa sem par, ou sem nada dentro, não muda a busca.
    assert_eq!((found("\"erro de login"), found("\"\" erro"), found("\"\"")), (3, 3, 0));
    assert_eq!(fts_query("a \"b-c d\" e"), Some("\"a\"* \"b c d\" \"e\"*".into()));
}

#[test]
fn busca_acha_prompt_resultado_e_eventos_sem_acento() {
    let store = Store::in_memory().unwrap();
    let mut a = task("2026-11-24T10:00:00Z", "claude_code", None, "running", 0.0);
    a.spec.prompt = "Corrigir a autenticação do login".into();
    store.save_task(&a).unwrap();
    let b = task("2026-11-24T11:00:00Z", "codex", None, "completed", 0.0);
    store.save_task(&b).unwrap();
    store.append_event(&event(&b, 1, serde_json::json!({"type": "message", "text": "Rodei os testes de integração"}))).unwrap();
    store.append_event(&event(&b, 2, serde_json::json!({"type": "tool_call", "id": null, "name": "Bash", "input": {"command": "cargo test"}}))).unwrap();
    store.append_event(&event(&b, 3, serde_json::json!({"type": "status", "status": "completed"}))).unwrap();

    let found = store.search("autenticacao", 10).unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].task.id, a.id);
    assert_eq!(found[0].hits[0].kind, "task");
    assert!(found[0].hits[0].snippet.contains("\u{2}autenticação\u{3}"));

    let found = store.search("integr", 10).unwrap();
    assert_eq!(found[0].task.id, b.id);
    assert_eq!(found[0].hits[0].seq, 1);
    assert_eq!(store.search("cargo", 10).unwrap()[0].hits[0].kind, "tool_call");
    assert!(store.search("completed", 10).unwrap().iter().all(|r| r.hits.iter().all(|h| h.kind != "status")));

    // O resultado entra quando a tarefa é atualizada, e sai quando ela é apagada.
    a.summary = Some("Trocado o hash para argon2".into());
    store.save_task(&a).unwrap();
    assert_eq!(store.search("argon2", 10).unwrap().len(), 1);
    assert_eq!(store.search("autenticação login", 10).unwrap().len(), 1);
    store.delete_task(a.id).unwrap();
    assert!(store.search("argon2", 10).unwrap().is_empty());
    assert!(store.search("  \"*  ", 10).unwrap().is_empty());
}

#[test]
fn filtro_de_ativas_deixa_de_fora_quem_terminou_e_quem_espera_revisao() {
    let store = Store::in_memory().unwrap();
    let mut ids = Vec::new();
    for status in ["queued", "running", "waiting", "blocked", "review", "completed", "failed", "cancelled"] {
        let t = task("2026-11-24T10:00:00Z", "codex", None, status, 0.0);
        ids.push((t.id, t.status));
        store.save_task(&t).unwrap();
    }
    let filter = StoreFilter { active: true, ..Default::default() };
    let mut got: Vec<Uuid> = store.list_tasks(50, None, &filter).unwrap().iter().map(|t| t.id).collect();
    let mut want: Vec<Uuid> = ids.iter().filter(|(_, s)| !s.is_settled()).map(|(id, _)| *id).collect();
    got.sort();
    want.sort();
    assert_eq!((got.len(), got), (4, want));
}

#[test]
fn listas_de_estado_do_sql_seguem_os_predicados() {
    use TaskStatus::*;
    for status in [Queued, Running, Waiting, Blocked, Review, Completed, Failed, Cancelled] {
        let quoted = format!("'{}'", status.as_str());
        assert_eq!(UNSETTLED.contains(&quoted), !status.is_settled(), "{status:?}");
        assert_eq!(SUCCEEDED.contains(&quoted), status.succeeded(), "{status:?}");
    }
}

#[test]
fn concluidas_com_worktree_aberta_de_um_banco_antigo_passam_para_revisao() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("av.db");
    let old = |status: &str, worktree: Option<&str>| {
        let mut data = serde_json::to_value(task("2026-11-24T10:00:00Z", "codex", None, status, 0.1)).unwrap();
        if let Some(state) = worktree {
            data["worktree"] = serde_json::json!({
                "repo": "/p", "name": "x", "path": "/w", "dir": "/w", "branch": "av/x", "base": "a", "state": state
            });
        }
        data
    };
    let rows = [
        (old("completed", Some("active")), "review"),
        (old("completed", Some("merged")), "completed"),
        (old("completed", None), "completed"),
        (old("failed", Some("active")), "failed"),
    ];
    let conn = Connection::open(&path).unwrap();
    conn.execute_batch(
        "CREATE TABLE tasks (id TEXT PRIMARY KEY, status TEXT NOT NULL, created_at TEXT NOT NULL, data TEXT NOT NULL);",
    )
    .unwrap();
    for (data, _) in &rows {
        conn.execute(
            "INSERT INTO tasks VALUES (?1, ?2, ?3, ?4)",
            params![data["id"].as_str(), data["status"].as_str(), data["created_at"].as_str(), data.to_string()],
        )
        .unwrap();
    }
    drop(conn);
    // Na segunda abertura nada muda.
    for _ in 0..2 {
        let store = Store::open(&path).unwrap();
        for (before, expected) in &rows {
            let (status, data): (String, String) = store
                .read()
                .query_row("SELECT status, data FROM tasks WHERE id = ?1", [before["id"].as_str()], |r| Ok((r.get(0)?, r.get(1)?)))
                .unwrap();
            assert_eq!(&status, expected);
            let mut want = before.clone();
            want["status"] = (*expected).into();
            want["origin"] = "user".into();
            assert_eq!(serde_json::from_str::<serde_json::Value>(&data).unwrap(), want, "só o estado e quem pediu mudam");
        }
        assert_eq!(store.last_change_seq().unwrap(), 0, "a migração não é uma mudança da tarefa");
        assert_eq!(store.search("p", 10).unwrap().len(), rows.len());
    }
}

#[test]
fn banco_antigo_ganha_o_indice_com_o_que_ja_existia() {
    let conn = Connection::open_in_memory().unwrap();
    conn.execute_batch(
        "CREATE TABLE tasks (id TEXT PRIMARY KEY, status TEXT NOT NULL, created_at TEXT NOT NULL, data TEXT NOT NULL);
             CREATE TABLE events (task_id TEXT NOT NULL, seq INTEGER NOT NULL, data TEXT NOT NULL, PRIMARY KEY (task_id, seq));",
    )
    .unwrap();
    let old = task("2026-11-24T10:00:00Z", "codex", None, "completed", 0.0);
    conn.execute(
        "INSERT INTO tasks VALUES (?1, 'completed', ?2, ?3)",
        params![old.id.to_string(), old.created_at.to_rfc3339(), serde_json::to_string(&old).unwrap()],
    )
    .unwrap();
    let ev = event(&old, 1, serde_json::json!({"type": "message", "text": "migração antiga"}));
    conn.execute(
        "INSERT INTO events VALUES (?1, 1, ?2)",
        params![old.id.to_string(), serde_json::to_string(&ev).unwrap()],
    )
    .unwrap();
    let store = Store::init(conn).unwrap();
    assert_eq!(store.search("migracao", 10).unwrap().len(), 1);
    // Abrir de novo não duplica.
    assert_eq!(store.search("migracao", 10).unwrap()[0].hits.len(), 1);
}

fn session_file() -> SessionFile {
    SessionFile { path: "/s.jsonl".into(), size: 10, mtime: 1, offset: 10, state: Default::default(), skipped: false, parent: None, root: None }
}

#[test]
fn ferramentas_das_sessoes_somam_por_nome_e_contam_sessoes() {
    let store = Store::in_memory().unwrap();
    let bucket = |tools: &[(&str, u64)]| crate::session_stats::UsageBucket {
        tool_calls: tools.iter().map(|(_, n)| n).sum(),
        tools: tools.iter().map(|(t, n)| ((*t).to_owned(), *n)).collect(),
        ..Default::default()
    };
    let chunk = |hour: &str, tools: &[(&str, u64)]| {
        std::collections::HashMap::from([((hour.to_owned(), "opus".to_owned()), bucket(tools))])
    };
    let file = session_file();
    store.save_session_chunk(AgentKind::ClaudeCode, "a", None, None, &file, false, &chunk("2026-11-24T10", &[("Bash", 2), ("Read", 1)]), &[]).unwrap();
    // O trecho seguinte soma na mesma hora.
    store.save_session_chunk(AgentKind::ClaudeCode, "a", None, None, &file, false, &chunk("2026-11-24T10", &[("Bash", 1)]), &[]).unwrap();
    store.save_session_chunk(AgentKind::ClaudeCode, "b", None, None, &file, false, &chunk("2026-11-24T12", &[("Bash", 4)]), &[]).unwrap();
    // Antes do período: fica de fora.
    store.save_session_chunk(AgentKind::ClaudeCode, "c", None, None, &file, false, &chunk("2026-10-01T12", &[("Grep", 9)]), &[]).unwrap();
    let rows = store.session_tool_usage("2026-11-20T00:00:00Z".parse().unwrap(), 10).unwrap();
    assert_eq!(rows, vec![
        ToolUsage { agent: AgentKind::ClaudeCode, tool: "Bash".into(), calls: 7, tasks: 2 },
        ToolUsage { agent: AgentKind::ClaudeCode, tool: "Read".into(), calls: 1, tasks: 1 },
    ]);
    // Reler a sessão do zero apaga as ferramentas dela.
    store.save_session_chunk(AgentKind::ClaudeCode, "a", None, None, &file, true, &Default::default(), &[]).unwrap();
    let rows = store.session_tool_usage("2026-11-20T00:00:00Z".parse().unwrap(), 10).unwrap();
    assert_eq!(rows.iter().map(|r| (r.tool.as_str(), r.calls)).collect::<Vec<_>>(), vec![("Bash", 4)]);
}

#[test]
fn indice_de_sessoes_sem_ferramentas_e_refeito() {
    let conn = Connection::open_in_memory().unwrap();
    conn.execute_batch(
        "CREATE TABLE session_files (agent TEXT NOT NULL, id TEXT NOT NULL, path TEXT NOT NULL, cwd TEXT, title TEXT,
                 size INTEGER NOT NULL, mtime INTEGER NOT NULL, offset INTEGER NOT NULL, state TEXT NOT NULL,
                 skipped INTEGER NOT NULL DEFAULT 0, PRIMARY KEY (agent, id));
             INSERT INTO session_files VALUES ('claude_code', 'a', '/s.jsonl', NULL, NULL, 10, 1, 10, '{}', 0);",
    )
    .unwrap();
    let store = Store::init(conn).unwrap();
    // Sem a posição gravada, o indexador lê a sessão de novo, agora com os nomes das ferramentas.
    assert!(store.session_file(AgentKind::ClaudeCode, "a").unwrap().is_none());
}

#[test]
fn banco_dos_primeiros_builds_perde_o_indice_unico_que_descartava_eventos() {
    let conn = Connection::open_in_memory().unwrap();
    conn.execute_batch(
        "CREATE TABLE comms_events (agent TEXT NOT NULL, session TEXT NOT NULL, seq INTEGER NOT NULL, kind TEXT NOT NULL,
                 key TEXT, aux TEXT, at TEXT, data TEXT NOT NULL, PRIMARY KEY (agent, session, seq));
             CREATE UNIQUE INDEX comms_events_once ON comms_events(agent, session, kind, key) WHERE key IS NOT NULL;",
    )
    .unwrap();
    let store = Store::init(conn).unwrap();
    // Dois resumos do mesmo teammate têm a mesma chave e precisam ficar os dois.
    let report = |body: &str| crate::comms::CommsEvent::Received {
        key: Some("idle:a1".into()),
        from: Some("delta".into()),
        from_session: Some("a1".into()),
        handback: true,
        body: Some(body.into()),
        delivered_at: "2026-11-25T03:35:53Z".parse().unwrap(),
        read_at: None,
        delivery: None,
        encrypted: false,
    };
    store
        .save_session_chunk(AgentKind::ClaudeCode, "lider", None, None, &session_file(), false, &Default::default(), &[report("primeiro"), report("último")])
        .unwrap();
    let events = crate::comms::CommsSource::session_events(&store, AgentKind::ClaudeCode, "lider").unwrap();
    assert_eq!(events.len(), 2);
}

#[test]
fn etiquetas_filtram_e_contam() {
    let store = Store::in_memory().unwrap();
    let mut a = task("2026-11-24T10:00:00Z", "claude_code", None, "completed", 0.0);
    a.labels = vec!["bug".into(), "sprint-12".into()];
    let mut b = task("2026-11-24T11:00:00Z", "codex", None, "running", 0.0);
    b.labels = vec!["bug".into()];
    let c = task("2026-11-24T12:00:00Z", "codex", None, "failed", 0.0);
    for t in [&a, &b, &c] {
        store.save_task(t).unwrap();
    }

    let filter = |label: &str| StoreFilter { label: Some(label.into()), ..StoreFilter::default() };
    let ids = |f: &StoreFilter| store.list_tasks(10, None, f).unwrap().into_iter().map(|t| t.id).collect::<Vec<_>>();
    assert_eq!(ids(&filter("bug")), vec![b.id, a.id]);
    assert_eq!(ids(&filter("sprint-12")), vec![a.id]);
    assert!(ids(&filter("outra")).is_empty());

    let counts = store.task_counts(&filter("bug")).unwrap();
    assert_eq!((counts.completed, counts.running, counts.failed), (1, 1, 0));

    let labels = store.labels().unwrap();
    assert_eq!(
        labels.iter().map(|l| (l.label.as_str(), l.count)).collect::<Vec<_>>(),
        vec![("bug", 2), ("sprint-12", 1)]
    );
}

#[test]
fn filtra_pelos_itens_de_origem() {
    let store = Store::in_memory().unwrap();
    let from = |created: &str, provider: &str, id: &str| {
        let mut t = task(created, "codex", None, "completed", 0.0);
        t.spec.source = Some(crate::model::WorkItemRef {
            provider: provider.parse().unwrap(),
            id: id.into(),
            title: "t".into(),
            url: format!("https://x/{id}"),
        });
        t
    };
    let a = from("2026-11-24T10:00:00Z", "azure_devops", "345");
    let b = from("2026-11-24T11:00:00Z", "azure_devops", "346");
    let c = from("2026-11-24T12:00:00Z", "github", "345");
    let d = task("2026-11-24T13:00:00Z", "codex", None, "running", 0.0);
    for t in [&a, &b, &c, &d] {
        store.save_task(t).unwrap();
    }
    let ids = |provider: &str, items: &[&str]| {
        let filter = StoreFilter {
            source: Some(StoreSource {
                provider: provider.into(), ids: items.iter().map(|i| i.to_string()).collect(), ..Default::default()
            }),
            ..StoreFilter::default()
        };
        store.list_tasks(10, None, &filter).unwrap().into_iter().map(|t| t.id).collect::<Vec<_>>()
    };
    assert_eq!(ids("azure_devops", &["345", "346"]), vec![b.id, a.id]);
    assert_eq!(ids("github", &["345"]), vec![c.id]);
    assert!(ids("azure_devops", &["999"]).is_empty());
}

#[test]
fn itens_de_origem_por_lugar_e_por_referencia() {
    use crate::integrations::ProviderId;
    use crate::providers::rules::item_home;
    let github = ProviderId::new("github").unwrap();
    let store = Store::in_memory().unwrap();
    let link = |url: &str| crate::model::WorkItemRef {
        provider: github.clone(), id: "12".into(), title: "t".into(), url: url.into(),
    };
    let here = "https://github.com/Dono/app/issues/12";
    let elsewhere = "https://github.com/dono/app-2/issues/12";
    let mut tasks = Vec::new();
    for (n, (source, related)) in
        [(Some(here), None), (Some(elsewhere), None), (None, Some(here)), (None, Some(elsewhere)), (None, None)].into_iter().enumerate()
    {
        let mut t = task(&format!("2026-11-24T1{n}:00:00Z"), "codex", None, "completed", 0.0);
        t.spec.source = source.map(link);
        t.spec.related = related.map(link).into_iter().collect();
        store.save_task(&t).unwrap();
        tasks.push(t.id);
    }
    let found = |home: bool, related: bool| {
        let homes = if home { item_home(&github, "https://github.com/dono/app").unwrap() } else { Vec::new() };
        let source = StoreSource { provider: "github".into(), ids: vec!["12".into()], homes, related };
        let filter = StoreFilter { source: Some(source), ..StoreFilter::default() };
        let mut ids: Vec<_> = store.list_tasks(10, None, &filter).unwrap().into_iter().map(|t| t.id).collect();
        ids.reverse();
        ids
    };
    // `app` não pega `app-2`, e maiúsculas no endereço não contam.
    assert_eq!(found(true, false), [tasks[0]]);
    assert_eq!(found(true, true), [tasks[0], tasks[2]]);
    assert_eq!(found(false, false), [tasks[0], tasks[1]]);
    assert_eq!(found(false, true), [tasks[0], tasks[1], tasks[2], tasks[3]]);
}

#[test]
fn ferramentas_mais_usadas_por_agent() {
    let store = Store::in_memory().unwrap();
    let a = task("2026-11-24T10:00:00Z", "claude_code", None, "completed", 0.0);
    let b = task("2026-11-24T11:00:00Z", "codex", None, "completed", 0.0);
    let old = task("2020-01-01T00:00:00Z", "codex", None, "completed", 0.0);
    for t in [&a, &b, &old] {
        store.save_task(t).unwrap();
    }
    let call = |t: &Task, seq, name: &str| event(t, seq, serde_json::json!({"type": "tool_call", "id": null, "name": name, "input": {}}));
    for (t, seq, name) in [(&a, 1, "Bash"), (&a, 2, "Bash"), (&a, 3, "Read"), (&b, 1, "shell"), (&old, 1, "shell")] {
        store.append_event(&call(t, seq, name)).unwrap();
    }
    let since: DateTime<Utc> = "2026-11-01T00:00:00Z".parse().unwrap();
    let tools = store.tool_usage(since, 10).unwrap();
    let pairs: Vec<_> = tools.iter().map(|t| (t.agent, t.tool.as_str(), t.calls, t.tasks)).collect();
    assert_eq!(pairs, vec![
        (AgentKind::ClaudeCode, "Bash", 2, 1),
        (AgentKind::ClaudeCode, "Read", 1, 1),
        (AgentKind::Codex, "shell", 1, 1),
    ]);
}

#[test]
fn uso_de_ferramentas_sai_so_do_indice_e_confere_o_tipo() {
    let store = Store::in_memory().unwrap();
    let a = task("2026-11-24T10:00:00Z", "claude_code", None, "completed", 0.0);
    let b = task("2026-11-25T10:00:00Z", "claude_code", None, "completed", 0.0);
    for t in [&a, &b] {
        store.save_task(t).unwrap();
    }
    let call = |t, seq, name: &str| event(t, seq, serde_json::json!({"type": "tool_call", "id": null, "name": name, "input": {"command": "x"}}));
    // Os dois últimos só citam o trecho que a condição do índice procura: no texto e num objeto dentro da entrada.
    let quoted = serde_json::json!({"type": "message", "text": r#"{"type":"tool_call","name":"Falsa"}"#});
    let nested = serde_json::json!({"type": "permission_request", "request_id": "p", "tool": "Falsa", "name": "Falsa", "input": {"type": "tool_call"}});
    for event in [call(&a, 1, "Bash"), call(&a, 2, "Bash"), call(&b, 1, "Bash"), call(&b, 2, "Read"), event(&b, 3, quoted), event(&b, 4, nested)] {
        store.append_event(&event).unwrap();
    }
    let conn = store.read();
    let cited: i64 = conn.query_row("SELECT COUNT(*) FROM events WHERE instr(data, '\"type\":\"tool_call\"') > 0", [], |r| r.get(0)).unwrap();
    assert_eq!(cited, 5, "o pedido de permissão entra no índice");
    let rows = |sql: &str| -> Vec<(String, String, i64, i64)> {
        let mut stmt = conn.prepare(sql).unwrap();
        let rows = stmt.query_map(params!["2026-11-01T00:00:00+00:00", 10], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))).unwrap();
        rows.collect::<Result<_, _>>().unwrap()
    };
    // A consulta de antes do índice.
    let before = "SELECT json_extract(t.data, '$.agent'), json_extract(e.data, '$.name'), COUNT(*), COUNT(DISTINCT e.task_id)
        FROM events e JOIN tasks t ON t.id = e.task_id WHERE json_extract(e.data, '$.type') = 'tool_call' AND t.created_at >= ?1
        GROUP BY 1, 2 ORDER BY 3 DESC, 2 LIMIT ?2";
    assert_eq!(rows(reports::TOOL_USAGE), rows(before));
    assert_eq!(rows(before), [("claude_code".into(), "Bash".into(), 3, 2), ("claude_code".into(), "Read".into(), 1, 1)]);
    let plan: Vec<String> = conn.prepare(&format!("EXPLAIN QUERY PLAN {}", reports::TOOL_USAGE)).unwrap()
        .query_map(params!["x", 10], |r| r.get(3)).unwrap().collect::<Result<_, _>>().unwrap();
    assert!(plan.iter().any(|step| step.contains("USING COVERING INDEX events_tool_calls")), "{plan:?}");
}

#[test]
fn amostras_da_estimativa_filtram_modelo_preset_e_periodo() {
    let store = Store::in_memory().unwrap();
    let preset = Uuid::new_v4();
    let mut a = task("2026-11-24T10:00:00Z", "claude_code", Some("opus"), "completed", 0.5);
    a.spec.preset_id = Some(preset);
    let b = task("2026-11-24T11:00:00Z", "claude_code", Some("sonnet"), "failed", 0.1);
    let running = task("2026-11-24T12:00:00Z", "claude_code", Some("opus"), "running", 0.0);
    let cancelled = task("2026-11-24T12:00:00Z", "claude_code", Some("opus"), "cancelled", 0.0);
    let old = task("2020-01-01T00:00:00Z", "claude_code", Some("opus"), "completed", 9.0);
    let codex = task("2026-11-24T13:00:00Z", "codex", None, "completed", 0.2);
    for t in [&a, &b, &running, &cancelled, &old, &codex] {
        store.save_task(t).unwrap();
    }
    let since: DateTime<Utc> = "2026-11-01T00:00:00Z".parse().unwrap();
    let claude = StoreFilter { agent: Some(AgentKind::ClaudeCode), ..StoreFilter::default() };

    let all = store.estimate_samples(since, &claude, None, None, 10).unwrap();
    assert_eq!(all.len(), 2);
    // Mais recentes primeiro.
    assert!(!all[0].completed);
    assert_eq!(all[1].cost_usd, Some(0.5));
    assert_eq!(all[1].consumed_usd, Some(0.5));
    assert!((all[1].duration_s.unwrap() - 30.0).abs() < 0.01);

    assert_eq!(store.estimate_samples(since, &claude, Some("opus"), None, 10).unwrap().len(), 1);
    assert_eq!(store.estimate_samples(since, &StoreFilter::default(), None, Some(preset), 10).unwrap().len(), 1);
    assert_eq!(store.estimate_samples(since, &claude, None, None, 1).unwrap().len(), 1);
    let elsewhere = StoreFilter { within: Some("/outro".into()), ..claude.clone() };
    assert!(store.estimate_samples(since, &elsewhere, None, None, 10).unwrap().is_empty());
}

#[test]
fn filtro_de_pasta_pega_a_pasta_e_as_de_dentro_e_usa_o_indice() {
    let store = Store::in_memory().unwrap();
    // O caminho como o daemon grava neste sistema (no Windows, `C:\proj\sub`).
    let p = |path: &str| if cfg!(windows) { format!("C:{}", path.replace('/', "\\")) } else { path.to_owned() };
    let ps = |paths: &[&str]| paths.iter().map(|path| p(path)).collect::<Vec<_>>();
    let mut ids = Vec::new();
    for (i, cwd) in ["/proj", "/proj/sub", "/proj-b", "/proj0", "/projeto", "/outra/proj", "/proj/50%_x"].into_iter().enumerate() {
        let mut t = task(&format!("2026-11-24T10:0{i}:00Z"), "codex", None, "completed", 0.0);
        t.spec.cwd = p(cwd);
        store.save_task(&t).unwrap();
        ids.push((cwd, t.id));
    }
    let within = |path: &str| {
        let filter = StoreFilter { within: Some(p(path)), ..StoreFilter::default() };
        let mut cwds: Vec<String> = store.list_tasks(50, None, &filter).unwrap().into_iter().map(|t| t.spec.cwd).collect();
        cwds.sort();
        cwds
    };
    assert_eq!(within("/proj"), ps(&["/proj", "/proj/50%_x", "/proj/sub"]));
    assert_eq!(within("/proj/"), ps(&["/proj", "/proj/50%_x", "/proj/sub"]));
    assert_eq!(within("/proj/50%_x"), ps(&["/proj/50%_x"]));
    let outside = StoreFilter { exclude: vec![p("/proj")], ..StoreFilter::default() };
    assert_eq!(store.task_counts(&outside).unwrap().completed, 4);

    let conn = store.read();
    for filter in [
        StoreFilter { within: Some(p("/proj")), ..Default::default() },
        StoreFilter { members: Some(vec![(p("/proj"), vec![]), (p("/proj-b"), vec![])]), ..Default::default() },
    ] {
        let mut sql = String::from("SELECT data FROM tasks WHERE 1");
        let mut args = Vec::new();
        filter.push_where(&mut sql, &mut args, true);
        let plan: Vec<String> = conn
            .prepare(&format!("EXPLAIN QUERY PLAN {sql}"))
            .unwrap()
            .query_map(params_from_iter(args), |r| r.get::<_, String>(3))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert!(plan.iter().any(|step| step.contains("tasks_cwd_origin")), "{plan:?}");
    }
}

#[test]
fn banco_em_arquivo_le_pelas_conexoes_de_leitura_o_que_acabou_de_ser_gravado() {
    let dir = std::env::temp_dir().join(format!("av-store-{}", Uuid::new_v4()));
    let store = Store::open(&dir.join("av.db")).unwrap();
    assert_eq!(store.readers.len(), READERS);
    let t = task("2026-11-24T10:00:00Z", "codex", None, "running", 0.0);
    store.save_task(&t).unwrap();
    let events: Vec<TaskEvent> = (1..=5)
        .map(|seq| event(&t, seq, serde_json::json!({"type": "message", "text": format!("m{seq}")})))
        .collect();
    store.append_events(&events).unwrap();

    // Várias leituras seguidas passam por conexões diferentes e todas enxergam a gravação.
    for _ in 0..READERS * 2 {
        assert_eq!(store.get_task(t.id).unwrap().map(|x| x.id), Some(t.id));
        assert_eq!(store.last_seq(t.id).unwrap(), 5);
    }
    assert_eq!(store.events(t.id, Some(3)).unwrap().iter().map(|e| e.seq).collect::<Vec<_>>(), vec![4, 5]);
    assert_eq!(store.search("m4", 10).unwrap().len(), 1);
    assert!(store.size_bytes().unwrap() > 0);
    // Uma leitura em andamento não impede a gravação.
    let reading = store.read();
    store.save_task(&task("2026-11-24T11:00:00Z", "codex", None, "queued", 0.0)).unwrap();
    drop(reading);
    assert_eq!(store.task_counts(&StoreFilter::default()).unwrap().queued, 1);
    std::fs::remove_dir_all(dir).ok();
}

fn feed(store: &Store) -> Vec<crate::model::TaskChange> {
    store.changes_after(0, 1_000_000).unwrap().0
}

fn sem_buracos(changes: &[crate::model::TaskChange]) -> bool {
    changes.windows(2).all(|w| w[1].seq == w[0].seq + 1)
}

#[test]
fn feed_grava_nascimento_mudanca_de_estado_e_exclusao_e_ignora_o_resto() {
    use crate::model::TaskChangeKind::*;
    let store = Store::in_memory().unwrap();
    let mut t = task("2026-11-24T10:00:00Z", "codex", None, "queued", 0.0);
    store.save_task(&t).unwrap();
    // Gravar de novo sem mudar o estado não gera linha.
    store.save_task_state(&mut t).unwrap();
    t.status = TaskStatus::Running;
    store.save_task_state(&mut t).unwrap();
    // Anotação (só `notes`) não muda o estado: nenhuma linha.
    store.update_task(t.id, |t| { t.notes = "x".into(); true }).unwrap();
    t.status = TaskStatus::Completed;
    store.save_task_state(&mut t).unwrap();
    assert!(store.delete_task(t.id).unwrap());
    assert!(!store.delete_task(t.id).unwrap());
    let changes = feed(&store);
    let seen: Vec<_> = changes.iter().map(|c| (c.kind, c.from_status, c.to_status)).collect();
    assert_eq!(
        seen,
        vec![
            (Created, None, Some(TaskStatus::Queued)),
            (Status, Some(TaskStatus::Queued), Some(TaskStatus::Running)),
            (Status, Some(TaskStatus::Running), Some(TaskStatus::Completed)),
            (Deleted, Some(TaskStatus::Completed), None),
        ]
    );
    assert!(changes.iter().all(|c| c.task_id == t.id));
    assert!(sem_buracos(&changes) && changes[0].seq == 1);
    // `after` pula o que o cliente já viu; o menor e o último `seq` acompanham.
    let (after, oldest, last) = store.changes_after(2, 10).unwrap();
    assert_eq!(after.iter().map(|c| c.seq).collect::<Vec<_>>(), vec![3, 4]);
    assert_eq!((oldest, last), (1, 4));
}

/// A espera pelo usuário entra uma vez, na ordem do feed, e só aparece para quem pede.
#[test]
fn feed_conta_uma_vez_o_que_passa_a_esperar_o_usuario() {
    use crate::model::{TaskChangeKind, TaskWait, TaskWaitKind};
    let store = Store::in_memory().unwrap();
    let mut t = task("2026-11-24T10:00:00Z", "codex", None, "running", 0.0);
    store.save_task(&t).unwrap();
    let question = |number: u32, state: &str| -> crate::questions::AgentQuestion {
        serde_json::from_value(serde_json::json!({ "number": number, "text": "Sigo?", "state": state, "created_at": "2026-11-24T10:00:00Z" })).unwrap()
    };
    let asked = |list: Vec<crate::questions::AgentQuestion>| store.update_task(t.id, |t| { t.questions = list; true }).unwrap();
    asked(vec![question(1, "open")]);
    asked(vec![question(1, "open")]);
    asked(vec![question(1, "answered"), question(2, "open")]);
    asked(vec![question(1, "answered"), question(2, "answered")]);
    let request = |seq: u64, id: &str, tool: &str| -> TaskEvent {
        serde_json::from_value(serde_json::json!({ "task_id": t.id, "seq": seq, "ts": "2026-11-24T10:00:00Z", "type": "permission_request", "request_id": id, "tool": tool, "input": {} })).unwrap()
    };
    store.append_events(&[request(1, "r1", "AskUserQuestion"), request(2, "r2", "Bash")]).unwrap();
    t.status = TaskStatus::Completed;
    store.save_task_state(&mut t).unwrap();

    let all = store.changes_page(0, 100, true).unwrap().0;
    assert!(sem_buracos(&all));
    let waits: Vec<_> = all.iter().filter_map(|c| c.wait.clone().map(|w| (c.kind, c.from_status, c.to_status, w))).collect();
    let wait = |kind, id: &str| (TaskChangeKind::Waiting, None, None, TaskWait { kind, id: id.into() });
    assert_eq!(waits, [wait(TaskWaitKind::Question, "1"), wait(TaskWaitKind::Question, "2"), wait(TaskWaitKind::Question, "r1"), wait(TaskWaitKind::Permission, "r2")]);
    // Quem já seguia o feed continua vendo o de sempre, com o mesmo formato.
    let plain = feed(&store);
    assert_eq!(plain.iter().map(|c| c.kind).collect::<Vec<_>>(), [TaskChangeKind::Created, TaskChangeKind::Status]);
    assert!(serde_json::to_value(&plain[1]).unwrap().get("wait").is_none());
    // Para uma versão anterior, que não conhece a coluna, a linha é um estado que não mudou.
    let old: i64 = store.conn().query_row("SELECT COUNT(*) FROM task_changes WHERE wait IS NOT NULL AND kind = 'status' AND from_status = to_status", [], |r| r.get(0)).unwrap();
    assert_eq!(old, 4);
}

#[test]
fn o_feed_de_um_banco_de_antes_das_esperas_ganha_a_coluna() {
    let dir = std::env::temp_dir().join(format!("av-feed-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("av.db");
    {
        let store = Store::open(&path).unwrap();
        store.save_task(&task("2026-11-24T10:00:00Z", "codex", None, "queued", 0.0)).unwrap();
        store.conn().execute_batch("ALTER TABLE task_changes DROP COLUMN wait").unwrap();
    }
    let store = Store::open(&path).unwrap();
    assert_eq!(store.changes_page(0, 10, true).unwrap().0.len(), 1);
    drop(store);
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn feed_nao_perde_linha_com_gravacoes_concorrentes() {
    let store = std::sync::Arc::new(Store::in_memory().unwrap());
    let threads: Vec<_> = (0..8)
        .map(|n| {
            let store = store.clone();
            std::thread::spawn(move || {
                let mut t = task("2026-11-24T10:00:00Z", "codex", None, "queued", 0.0);
                store.save_task(&t).unwrap();
                for round in 0..10 {
                    t.status = if round % 2 == 0 { TaskStatus::Running } else { TaskStatus::Queued };
                    store.save_task_state(&mut t).unwrap();
                    // O usuário anota no meio (não muda o estado: sem linha).
                    store.update_task(t.id, |t| { t.notes = format!("{n}-{round}"); true }).unwrap();
                }
                t.id
            })
        })
        .collect();
    let ids: Vec<Uuid> = threads.into_iter().map(|t| t.join().unwrap()).collect();
    let changes = feed(&store);
    // Por tarefa: o nascimento e as 10 mudanças de estado.
    assert_eq!(changes.len(), 8 * 11);
    assert!(sem_buracos(&changes));
    for id in ids {
        let mine: Vec<_> = changes.iter().filter(|c| c.task_id == id).collect();
        assert_eq!(mine.len(), 11);
        // Em ordem: cada mudança parte do estado em que a anterior deixou a tarefa.
        assert!(mine.windows(2).all(|w| w[1].from_status == w[0].to_status));
    }
}

#[test]
fn feed_corta_por_idade_e_por_quantidade() {
    let store = Store::in_memory().unwrap();
    for _ in 0..10 {
        store.save_task(&task("2026-11-24T10:00:00Z", "codex", None, "queued", 0.0)).unwrap();
    }
    // Por quantidade: ficam as 4 mais novas.
    assert_eq!(store.trim_changes(Utc::now() - chrono::Duration::days(7), 4).unwrap(), 6);
    assert_eq!(feed(&store).iter().map(|c| c.seq).collect::<Vec<_>>(), vec![7, 8, 9, 10]);
    let (_, oldest, last) = store.changes_after(0, 10).unwrap();
    assert_eq!((oldest, last), (7, 10));
    // Por idade: tudo foi gravado antes de agora + 1 min.
    assert_eq!(store.trim_changes(Utc::now() + chrono::Duration::minutes(1), 100).unwrap(), 4);
    let (rest, oldest, last) = store.changes_after(0, 10).unwrap();
    assert!(rest.is_empty());
    // Vazio, o `seq` continua de onde parou (AUTOINCREMENT): o próximo será o 11.
    assert_eq!((oldest, last), (11, 10));
    store.save_task(&task("2026-11-24T10:00:00Z", "codex", None, "queued", 0.0)).unwrap();
    assert_eq!(feed(&store)[0].seq, 11);
}

#[test]
fn client_ref_e_unico_no_banco() {
    let store = Store::in_memory().unwrap();
    let mut a = task("2026-11-24T10:00:00Z", "codex", None, "queued", 0.0);
    a.client_ref = Some("ci:1".into());
    store.save_task(&a).unwrap();
    let mut b = task("2026-11-24T10:00:00Z", "codex", None, "queued", 0.0);
    b.client_ref = Some("ci:1".into());
    assert!(store.save_task(&b).is_err());
    // A gravação recusada não deixa linha no feed nem tarefa.
    assert_eq!(feed(&store).len(), 1);
    assert!(store.get_task(b.id).unwrap().is_none());
    assert_eq!(store.task_by_client_ref("ci:1").unwrap().map(|t| t.id), Some(a.id));
    assert!(store.task_by_client_ref("ci:2").unwrap().is_none());
    // Sem `client_ref`, nada a conferir.
    store.save_task(&task("2026-11-24T10:00:00Z", "codex", None, "queued", 0.0)).unwrap();
    store.save_task(&task("2026-11-24T10:00:00Z", "codex", None, "queued", 0.0)).unwrap();
}

#[test]
fn banco_sem_o_feed_nem_o_indice_do_client_ref_continua_abrindo() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("av.db");
    let old = task("2026-11-24T10:00:00Z", "codex", None, "completed", 0.0);
    {
        let conn = Connection::open(&path).unwrap();
        conn.execute_batch(
            "CREATE TABLE tasks (id TEXT PRIMARY KEY, status TEXT NOT NULL, created_at TEXT NOT NULL, data TEXT NOT NULL);",
        )
        .unwrap();
        conn.execute(
            "INSERT INTO tasks VALUES (?1, 'completed', ?2, ?3)",
            params![old.id.to_string(), old.created_at.to_rfc3339(), serde_json::to_string(&old).unwrap()],
        )
        .unwrap();
    }
    let store = Store::open(&path).unwrap();
    assert_eq!(store.get_task(old.id).unwrap().map(|t| t.id), Some(old.id));
    // O feed começa vazio (o que já existia não tem histórico) e passa a gravar.
    assert!(feed(&store).is_empty());
    store.update_task(old.id, |t| { t.status = TaskStatus::Failed; true }).unwrap();
    assert_eq!(feed(&store).len(), 1);
    let has_index: bool = store
        .read()
        .query_row("SELECT COUNT(*) > 0 FROM sqlite_master WHERE name = 'tasks_client_ref'", [], |r| r.get(0))
        .unwrap();
    assert!(has_index);
}

#[test]
fn filtra_por_pares_de_meta() {
    let store = Store::in_memory().unwrap();
    let mut ids = Vec::new();
    for (step, run) in [("a", "1"), ("a", "2"), ("b", "1")] {
        let mut t = task("2026-11-24T10:00:00Z", "codex", None, "completed", 0.0);
        t.meta = [("workflow.step".to_owned(), step.to_owned()), ("ci.run".to_owned(), run.to_owned())].into();
        store.save_task(&t).unwrap();
        ids.push(t.id);
    }
    store.save_task(&task("2026-11-24T10:00:00Z", "codex", None, "completed", 0.0)).unwrap();
    let found = |pairs: &[(&str, &str)]| {
        let filter = StoreFilter {
            meta: pairs.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect(),
            ..StoreFilter::default()
        };
        let mut got: Vec<Uuid> = store.list_tasks(10, None, &filter).unwrap().into_iter().map(|t| t.id).collect();
        got.sort();
        got
    };
    let sorted = |mut v: Vec<Uuid>| { v.sort(); v };
    assert_eq!(found(&[("workflow.step", "a")]), sorted(vec![ids[0], ids[1]]));
    assert_eq!(found(&[("workflow.step", "a"), ("ci.run", "1")]), vec![ids[0]]);
    assert!(found(&[("workflow.step", "c")]).is_empty());
    // O valor vai como parâmetro: aspas e `%` não mudam a consulta.
    assert!(found(&[("workflow.step", "a' OR 1=1 --")]).is_empty());
    // Chave fora da regra não filtra por nada (o `Manager` já a recusa antes).
    assert!(found(&[("workflow.\"step", "a")]).is_empty());
}

/// Bancos de antes da ADR 0050 guardam `edit` e `ask`: sem lê-los, a listagem falha inteira e o daemon não sobe.
#[test]
fn autonomia_antiga_gravada_abre_como_full_e_nao_impede_a_subida() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("antigo.db");
    drop(crate::Manager::open_with_limits(&db, crate::Limits::default()).unwrap());
    let store = Store::open(&db).unwrap();
    let (done, running) = (task("2026-01-01T00:00:00Z", "codex", None, "completed", 0.), task("2026-01-02T00:00:00Z", "codex", None, "running", 0.));
    store.save_task(&done).unwrap();
    store.save_task(&running).unwrap();
    drop(store);
    let conn = rusqlite::Connection::open(&db).unwrap();
    conn.execute("UPDATE tasks SET data = json_set(data, '$.autonomy', 'edit')", []).unwrap();
    assert!(conn.execute("UPDATE presets SET data = json_set(data, '$.autonomy', 'ask')", []).unwrap() > 0);
    drop(conn);

    let manager = crate::Manager::open_with_limits(&db, crate::Limits::default()).unwrap();
    assert!(manager.presets().unwrap().iter().all(|p| p.autonomy == crate::Autonomy::Full));
    drop(manager);
    let store = Store::open(&db).unwrap();
    for id in [done.id, running.id] {
        assert_eq!(store.get_task(id).unwrap().unwrap().spec.autonomy, crate::Autonomy::Full);
    }
}

/// Um banco de antes da ADR 0080 ganha as colunas e continua somando o que já tinha.
#[test]
fn uso_das_ferramentas_soma_as_linhas_antigas_e_as_causas() {
    use crate::connections::{ToolCallRecord, ToolOutcome as O, ToolOutcomeCount};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("av.db");
    {
        let store = Store::open(&path).unwrap();
        store.conn().execute_batch(&format!(
            "ALTER TABLE tool_calls DROP COLUMN outcome; ALTER TABLE tool_calls DROP COLUMN bytes;
             ALTER TABLE tool_calls DROP COLUMN cut; ALTER TABLE tool_calls DROP COLUMN catalog_ms;
             INSERT INTO tool_calls (at, origin, source, tool, ms, ok) VALUES ('{now}', 'task', 'mcp:a', 'x', 10, 1), ('{now}', 'terminal', 'mcp:a', 'x', 30, 0);",
            now = Utc::now().to_rfc3339(),
        )).unwrap();
    }
    let store = Store::open(&path).unwrap();
    let call = |tool: &str, outcome, bytes, cut| ToolCallRecord {
        origin: "task".into(), task_id: None, source: if tool == "wait" { "orchestration" } else { "mcp:a" }.into(), tool: tool.into(),
        ms: 50, catalog_ms: 8, outcome, bytes, cut,
    };
    for record in [call("x", O::Ok, Some(100), true), call("x", O::Canceled, None, false), call("wait", O::Ok, Some(4), false)] {
        store.record_tool_call(&record, 30).unwrap();
    }
    let usage = store.connection_tool_usage(Utc::now() - chrono::Duration::days(1)).unwrap();
    let x = &usage[0];
    assert_eq!((x.tool.as_str(), x.calls, x.errors, x.terminal_calls, x.avg_ms, x.max_ms, x.avg_catalog_ms), ("x", 4, 2, 1, 35, 50, 4));
    assert_eq!((x.avg_bytes, x.max_bytes, x.cut_calls, x.waits), (Some(100), Some(100), 1, false));
    let one = |outcome| ToolOutcomeCount { outcome, calls: 1 };
    assert_eq!(x.failures, [one(O::ToolError), one(O::Canceled)]);
    assert!(usage[1].waits);
}

#[test]
fn filtro_de_texto_ignora_maiusculas_com_acento_e_olha_o_titulo() {
    let store = Store::in_memory().unwrap();
    let mut t = task("2026-11-24T10:00:00Z", "codex", None, "completed", 0.0);
    t.spec.prompt = "Refazer os ÍNDICES da migração em ŁÓDŹ".into();
    t.title = Some("Faxina de sexta".into());
    store.save_task(&t).unwrap();
    let found = |text: &str| {
        let filter = StoreFilter { text: Some(text.into()), ..Default::default() };
        store.list_tasks(10, None, &filter).unwrap().len()
    };
    assert_eq!(found("índices"), 1);
    assert_eq!(found("MIGRAÇÃO"), 1);
    assert_eq!(found("faxina"), 1, "o título");
    assert_eq!(found("ŁÓDŹ"), 1, "letra que o banco não troca, escrita igual");
    assert_eq!(found("ausente"), 0);
}

#[test]
fn busca_acha_pelo_titulo_tambem_num_banco_de_antes() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("av.db");
    let mut t = task("2026-01-01T00:00:00Z", "codex", None, "completed", 0.);
    t.title = Some("Faxina de sexta".into());
    {
        let store = Store::open(&path).unwrap();
        // Os gatilhos de antes de o título entrar no índice.
        store.conn().execute_batch(
            "DROP TRIGGER search_task_update; DROP TRIGGER search_task_insert;
             CREATE TRIGGER search_task_insert AFTER INSERT ON tasks BEGIN
                INSERT INTO search (task_id, seq, kind, text) VALUES (NEW.id, 0, 'task', json_extract(NEW.data, '$.prompt'));
             END;
             CREATE TRIGGER search_task_update AFTER UPDATE OF data ON tasks BEGIN SELECT 1; END;",
        ).unwrap();
        store.save_task(&t).unwrap();
        assert!(store.search("faxina", 5).unwrap().is_empty());
    }
    for _ in 0..2 {
        let store = Store::open(&path).unwrap();
        let found = store.search("faxina", 5).unwrap();
        assert_eq!((found.len(), found[0].hits.len()), (1, 1));
    }
    let store = Store::open(&path).unwrap();
    t.title = Some("Outro nome".into());
    store.save_task(&t).unwrap();
    assert!(store.search("faxina", 5).unwrap().is_empty());
    assert_eq!(store.search("outro nome", 5).unwrap().len(), 1);
}

#[test]
fn consultas_das_worktrees_e_do_uso_das_sessoes_usam_indice() {
    let store = Store::in_memory().unwrap();
    let conn = store.read();
    let uses = |sql: &str, index: &str| {
        let plan: Vec<String> = conn
            .prepare(&format!("EXPLAIN QUERY PLAN {sql}"))
            .unwrap()
            .query_map([], |r| r.get::<_, String>(3))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert!(plan.iter().any(|step| step.contains(index)), "{index}: {plan:?}");
    };
    uses("SELECT data FROM tasks WHERE json_extract(data, '$.worktree.state') = 'active' ORDER BY created_at", "tasks_open_worktree");
    uses("SELECT data FROM tasks WHERE json_extract(data, '$.worktree.cleanup_pending') = 1 ORDER BY created_at", "tasks_worktree_cleanup");
    uses("SELECT data FROM tasks WHERE json_extract(data, '$.worktree.commit') IN ('a', 'b')", "tasks_merge_commit");
    uses("SELECT rowid FROM usage_observations WHERE source = 'sessions' AND agent = 'codex' AND session_parent = 'a'", "usage_session_parent");
    uses(
        "SELECT s.subject FROM session_files t CROSS JOIN usage_observations s ON s.session_parent = t.id WHERE s.source = 'sessions' AND s.agent = 'codex'",
        "usage_session_parent",
    );
}
