use super::*;
use crate::store::SessionFile;
use serde_json::json;

fn store() -> Store {
    let store = Store::in_memory().unwrap();
    store.conn().execute("DELETE FROM settings WHERE key = ?1", [DONE]).unwrap();
    store
}

fn ts(second: u32) -> DateTime<Utc> {
    format!("2026-01-01T10:00:{second:02}Z").parse().unwrap()
}

fn history(store: &Store, origin: &str) -> UsageHistory {
    store.usage_history(&HistoryFilter { origin: origin.parse().unwrap(), ..Default::default() }).unwrap()
}

fn totals(history: &UsageHistory) -> (u64, u64, f64) {
    let tokens = |pick: fn(&TokenUsage) -> u64| history.observations.iter().filter_map(|o| o.tokens.as_ref()).map(pick).sum();
    (tokens(|t| t.input), tokens(|t| t.output), history.observations.iter().filter_map(|o| o.money.api_equivalent_usd).sum())
}

/// Uma linha do Oh My Pi: um pedido de `who` ou uma resposta com uso.
fn asked_row(second: u32, who: &str) -> Value {
    json!({ "type": "message", "timestamp": ts(second), "message": { "role": "user", "attribution": who, "content": [{ "type": "text", "text": "faça" }] } })
}

fn answer_row(second: u32, input: u64, cost: f64) -> Value {
    json!({ "type": "message", "timestamp": ts(second), "message": { "role": "assistant", "model": "m", "provider": "p", "content": [],
        "usage": { "input": input, "output": 1, "cacheRead": 0, "cacheWrite": 0, "cost": { "total": cost } } } })
}

use serde_json::Value;

/// Grava o arquivo e conta o que há nele a partir de `from`, como o indexador.
fn index(store: &Store, path: &Path, state: &mut crate::session_stats::ParseState, from: u64) -> u64 {
    let text = std::fs::read(path).unwrap();
    let parsed = crate::session_stats::parse_lines(AgentKind::Omp, std::str::from_utf8(&text[from as usize..]).unwrap(), state);
    let offset = text.len() as u64;
    let file = SessionFile { path: path.display().to_string(), size: offset, mtime: 0, offset, state: state.clone(), skipped: false, parent: None, root: None };
    let pricing = store.history_session_pricing().unwrap();
    let update = SessionUpdate { expected_offset: from, after_legacy: None, reject_legacy: false, chunk_at: from,
        fingerprint: crate::session_stats::fingerprint(&std::fs::File::open(path).unwrap(), offset).unwrap(), samples: &parsed.usage };
    store.save_indexed_session_chunk(AgentKind::Omp, "s", None, None, &file, false, &HashMap::new(), &[], Some((&pricing, update))).unwrap();
    offset
}

fn lines(rows: &[Value]) -> String {
    rows.iter().map(|row| format!("{row}\n")).collect()
}

#[test]
fn a_hora_com_pedidos_de_dois_guarda_as_partes_e_soma_o_mesmo() {
    let (store, dir) = (store(), tempfile::tempdir().unwrap());
    let path = dir.path().join("s.jsonl");
    std::fs::write(&path, lines(&[asked_row(1, "user"), answer_row(2, 100, 0.5), asked_row(3, "agent"), answer_row(4, 30, 0.25)])).unwrap();
    let mut state = Default::default();
    let at = index(&store, &path, &mut state, 0);
    // Outro trecho, na mesma hora: segue do último pedido.
    std::fs::write(&path, format!("{}{}", std::fs::read_to_string(&path).unwrap(), lines(&[answer_row(5, 7, 0.125)]))).unwrap();
    index(&store, &path, &mut state, at);

    let all = history(&store, "");
    assert_eq!(all.observations.len(), 1, "a linha não se divide");
    assert_eq!(totals(&all), (137, 3, 0.875));
    let by: Vec<_> = all.by_origin.iter().map(|o| (o.origin, o.tokens_in, o.tokens_out, o.api_equivalent_usd)).collect();
    assert_eq!(by, [(Some(MessageOrigin::User), 100, 1, Some(0.5)), (Some(MessageOrigin::Agent), 37, 2, Some(0.375))]);
    let only = history(&store, "agent");
    assert_eq!((totals(&only), only.observations[0].origin, only.observations[0].first_at), ((37, 2, 0.375), Some(MessageOrigin::Agent), Some(ts(4))));
    let both = history(&store, "user,agent");
    assert_eq!((totals(&both), both.observations.len(), both.coverage.iter().map(|c| c.measured).sum::<u64>()), ((137, 3, 0.875), 1, 1), "uma hora é uma linha só");
    assert_eq!((both.observations[0].origins.len(), only.observations[0].origins.len()), (2, 0));
    assert_eq!((both.observations[0].first_at, both.observations[0].last_at), (Some(ts(2)), Some(ts(5))));
    let page = store.usage_history(&HistoryFilter { origin: "user,agent,unknown".parse().unwrap(), limit: Some(1), ..Default::default() }).unwrap();
    assert!(page.observations.len() == 1 && !page.more_observations);
    assert!(history(&store, "unknown").observations.is_empty());
    let sum = |origin: &str| store.durable_usage(&HistoryFilter { origin: origin.parse().unwrap(), ..Default::default() }).unwrap().iter().map(|r| r.tokens_in).sum::<u64>();
    assert_eq!((sum(""), sum("user"), sum("agent")), (137, 100, 37));
    let csv = store.usage_export(&HistoryFilter::default(), ',').unwrap();
    assert!(csv.lines().next().unwrap().ends_with(",origin") && csv.lines().nth(1).unwrap().ends_with(",user agent"), "{csv}");
}

#[test]
fn o_passado_das_sessoes_ganha_origem_sem_mudar_a_soma() {
    let (store, dir) = (store(), tempfile::tempdir().unwrap());
    let path = dir.path().join("s.jsonl");
    std::fs::write(&path, lines(&[asked_row(1, "user"), answer_row(2, 100, 0.5), asked_row(3, "agent"), answer_row(4, 30, 0.25)])).unwrap();
    index(&store, &path, &mut Default::default(), 0);
    // Como uma versão de antes deixou: sem origem na linha nem no estado do leitor.
    let forget = || {
        store.conn().execute("UPDATE usage_observations SET data = json_remove(data,'$.origin','$.origins')", []).unwrap();
        store.conn().execute("UPDATE session_files SET state = json_remove(state,'$.origin')", []).unwrap();
        store.conn().execute("DELETE FROM settings WHERE key = ?1", [DONE]).unwrap();
    };
    forget();
    let before = totals(&history(&store, ""));
    assert_eq!(store.backfill_usage_origin().unwrap(), 1);
    let after = history(&store, "");
    assert_eq!((totals(&after), after.observations.len()), (before, 1));
    assert_eq!(after.by_origin.iter().map(|o| (o.origin, o.tokens_in)).collect::<Vec<_>>(), [(Some(MessageOrigin::User), 100), (Some(MessageOrigin::Agent), 30)]);
    assert_eq!(after.by_origin.iter().filter_map(|o| o.api_equivalent_usd).sum::<f64>(), before.2);
    assert_eq!(store.session_file(AgentKind::Omp, "s").unwrap().unwrap().state.origin, Some(MessageOrigin::Agent));
    assert_eq!(store.backfill_usage_origin().unwrap(), 0, "uma vez por banco");

    // O que não fecha com o arquivo fica sem origem, e a soma continua.
    forget();
    store.conn().execute("UPDATE usage_observations SET data = json_set(data,'$.tokens.input',999)", []).unwrap();
    store.backfill_usage_origin().unwrap();
    let odd = history(&store, "");
    assert_eq!((totals(&odd).0, odd.by_origin[0].origin), (999, None));

    // O arquivo de agora não é o que foi contado.
    forget();
    std::fs::write(&path, lines(&[asked_row(1, "agent"), answer_row(2, 130, 0.75)]).repeat(2)).unwrap();
    store.backfill_usage_origin().unwrap();
    assert_eq!(history(&store, "").by_origin[0].origin, None);
}

/// Uma linha estragada não prende as outras, e a subida seguinte não relê tudo.
#[test]
fn o_erro_numa_sessao_nao_para_a_reconstrucao() {
    let (store, dir) = (store(), tempfile::tempdir().unwrap());
    let path = dir.path().join("s.jsonl");
    std::fs::write(&path, lines(&[asked_row(1, "user"), answer_row(2, 100, 0.5)])).unwrap();
    index(&store, &path, &mut Default::default(), 0);
    let conn = || store.conn();
    conn().execute("UPDATE usage_observations SET data = json_remove(data,'$.origin','$.origins')", []).unwrap();
    // Outra sessão, antes na ordem: o arquivo dela é uma pasta, que abre e não se lê.
    conn().execute("UPDATE session_files SET id = 'z'", []).unwrap();
    conn().execute("UPDATE usage_observations SET subject = 'z'", []).unwrap();
    conn().execute("UPDATE usage_session_cursors SET id = 'z'", []).unwrap();
    for table in ["session_files", "usage_session_cursors"] {
        let columns: Vec<String> = conn().prepare(&format!("SELECT name FROM pragma_table_info('{table}')")).unwrap().query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
        let picked = columns.iter().map(|c| match c.as_str() { "id" => "'a'".into(), "path" => format!("'{}'", dir.path().display()), "fingerprint" => "NULL".into(), c => c.to_owned() }).collect::<Vec<_>>();
        conn().execute(&format!("INSERT INTO {table} ({}) SELECT {} FROM {table}", columns.join(","), picked.join(",")), []).unwrap();
    }
    // O tamanho de uma pasta passa do que foi contado, para a leitura chegar a falhar.
    conn().execute("UPDATE session_files SET offset = 1 WHERE id = 'a'", []).unwrap();
    conn().execute("UPDATE usage_session_cursors SET offset = 1 WHERE id = 'a'", []).unwrap();
    assert!(store.backfill_one_session(AgentKind::Omp, "a", dir.path(), &store.history_session_pricing().unwrap()).is_err());
    assert_eq!(store.backfill_usage_origin().unwrap(), 1);
    assert_eq!(history(&store, "user").observations.len(), 1);
    assert!(has_setting(&store.read(), DONE).unwrap());
}

#[test]
fn o_uso_de_uma_tarefa_e_de_quem_abriu_o_turno() {
    let store = store();
    let task: Task = serde_json::from_value(json!({
        "id": Uuid::new_v4(), "agent": "claude_code", "cwd": "/p", "prompt": "p", "status": "completed", "created_at": ts(0), "started_at": ts(0), "finished_at": ts(40), "turns": 3,
    })).unwrap();
    store.save_task(&task).unwrap();
    let event = |seq: u64, kind: Value| {
        let mut data = json!({ "task_id": task.id, "seq": seq, "ts": ts(seq as u32) });
        data.as_object_mut().unwrap().extend(kind.as_object().unwrap().clone());
        store.conn().execute("INSERT INTO events (task_id, seq, data) VALUES (?1, ?2, ?3)", params![task.id.to_string(), seq as i64, data.to_string()]).unwrap();
    };
    event(1, json!({ "type": "user_message", "text": "a", "origin": "agent" }));
    event(2, json!({ "type": "status", "status": "running" }));
    event(3, json!({ "type": "user_message", "text": "no meio", "origin": "user" }));
    event(4, json!({ "type": "status", "status": "completed" }));
    // Uma entrega abre o segundo; o terceiro, a CLI abriu sozinha.
    event(5, json!({ "type": "delivery", "items": [] }));
    event(6, json!({ "type": "status", "status": "running" }));
    event(7, json!({ "type": "status", "status": "completed" }));
    event(8, json!({ "type": "status", "status": "running" }));
    event(9, json!({ "type": "status", "status": "completed" }));
    for turn in 1..=3u32 {
        let task = Task { turns: turn, ..task.clone() };
        let tokens = TokenUsage { input: u64::from(turn) * 10, ..Default::default() };
        let usage = TurnUsage { at: ts(turn), first_at: None, last_at: ts(turn), active_seconds: None, model: None, provider: None, plan: None, tokens: Some(tokens),
            money: Default::default(), attribution: Default::default(), partial: false, origin: None };
        record_turn(&store.conn(), &task, 0, &[usage]).unwrap();
    }
    let before = totals(&history(&store, ""));
    assert_eq!(store.backfill_usage_origin().unwrap(), 3);
    let after = history(&store, "");
    assert_eq!(totals(&after), before);
    assert_eq!((totals(&history(&store, "agent")).0, totals(&history(&store, "system")).0), (10, 50));
    assert!(history(&store, "user").observations.is_empty());
}

#[test]
fn o_dinheiro_dividido_soma_o_da_linha() {
    let total = UsageMoney { api_equivalent_usd: Some(1.0), spent_reported_usd: Some(0.3), ..Default::default() };
    let parts = split_money(&total, &[1.0, 1.0, 1.0]);
    let sum = |pick: fn(&UsageMoney) -> Option<f64>| parts.iter().filter_map(pick).sum::<f64>();
    assert!((sum(|m| m.api_equivalent_usd) - 1.0).abs() < 1e-12 && (sum(|m| m.spent_reported_usd) - 0.3).abs() < 1e-12);
    assert!(parts.iter().all(|m| m.legacy_spent_usd.is_none()));
    assert_eq!(split_money(&total, &[0.0, 0.0])[0].api_equivalent_usd, Some(0.5));
}
