use super::*;

fn date(s: &str) -> DateTime<Utc> { s.parse().unwrap() }

fn task(at: DateTime<Utc>, status: TaskStatus) -> Task {
    serde_json::from_value(serde_json::json!({
        "id": Uuid::new_v4(), "agent": "claude_code", "cwd": "/proj", "prompt": "não copiar",
        "status": status, "created_at": at, "started_at": at, "finished_at": at + Duration::seconds(30)
    })).unwrap()
}

fn turn(at: DateTime<Utc>, cost: Option<f64>) -> TurnUsage {
    let tokens = TokenUsage { input: 11, output: 3, cached: 2, cache_write: 1 };
    TurnUsage { at, first_at: None, last_at: at, active_seconds: None, model: Some("modelo".into()), provider: None,
        plan: None, tokens: Some(tokens), money: UsageMoney::observed(UsageInput { agent: AgentKind::ClaudeCode,
              model: "modelo", tokens: &tokens, reported_usd: cost, subscription: false, price: None }),
        attribution: UsageAttribution::default(), partial: false }
}

#[test]
fn historico_uso_preserva_tentativas_aceite_e_zero_ao_apagar_tarefas() {
    let store = Store::in_memory().unwrap();
    let at = date("2025-02-03T12:00:00Z");
    let later = at + Duration::days(1);
    let project = Uuid::new_v4();
    let item = Uuid::new_v4();
    let mut failed = task(at, TaskStatus::Failed);
    let mut completed = task(later, TaskStatus::Completed);
    completed.retry_of = Some(failed.id);
    let mut first = turn(at, Some(2.0));
    first.attribution.work_item_id = Some(item);
    let mut second = turn(later, Some(0.0));
    second.attribution.work_item_id = Some(item);
    store.save_task_with_turn(&mut failed, 0, &[first]).unwrap();
    store.save_task_with_turn(&mut completed, 0, &[second.clone()]).unwrap();
    store.save_task_with_turn(&mut completed, 0, &[second]).unwrap();
    let before_acceptance = store.usage_history(&HistoryFilter::default()).unwrap();
    assert_eq!(before_acceptance.deliveries.accepted_work_items, 0);
    assert_eq!(before_acceptance.deliveries.completed_executions, 1);
    record_usage_acceptance(&store.conn(), item, project, later + Duration::minutes(1)).unwrap();
    store.delete_task(failed.id).unwrap();
    store.delete_task(completed.id).unwrap();
    let filter = HistoryFilter { from: Some(later), ..Default::default() };
    let history = store.usage_history(&filter).unwrap();
    assert_eq!(history.observations.len(), 1);
    assert_eq!(history.observations[0].money.spent_reported_usd, Some(0.0));
    assert_eq!(history.deliveries.spent_usd, Some(2.0));
    assert_eq!(history.deliveries.accepted_spent_usd, Some(2.0));
    assert_eq!(history.deliveries.accepted_work_items, 1);
    let csv = store.usage_export(&filter, ';').unwrap();
    assert_eq!(csv.lines().count(), 3);
    assert!(csv.contains("spent_reported_usd;spent_estimated_usd;legacy_spent_usd;api_equivalent_usd"));
    assert!(!csv.contains("não copiar"));
}

#[test]
fn historico_uso_migra_antes_do_reset_e_nao_duplica_ao_reabrir() {
    let tmp = tempfile::tempdir().unwrap();
    let db = tmp.path().join("av.db");
    let store = Store::open(&db).unwrap();
    let at = date("2025-02-03T12:00:00Z");
    let mut old = task(at, TaskStatus::Completed);
    old.turns = 3;
    old.cost_estimated = true;
    old.cost_usd = Some(2.0);
    store.save_task(&old).unwrap();
    let buckets = HashMap::from([(("2025-02-03T12".into(), "modelo".into()), crate::session_stats::UsageBucket {
        tokens: TokenUsage { input: 100, output: 1, ..Default::default() },
        cost: 0.0, has_cost: true, first_at: Some(at), last_at: Some(at), ..Default::default()
    })]);
    let file = super::super::SessionFile { path: "/ausente/transcript.jsonl".into(), size: 100, mtime: 0, offset: 100,
        state: Default::default(), skipped: false, parent: None, root: None };
    store.save_session_chunk(AgentKind::Omp, "sessão", Some("/proj"), None, &file, false, &buckets, &[]).unwrap();
    store.conn().execute_batch("DELETE FROM usage_attempts; DELETE FROM settings WHERE key IN ('usage_history_v1','comms_index_version');").unwrap();
    drop(store);
    for _ in 0..2 {
        let reopened = Store::open(&db).unwrap();
        let history = reopened.usage_history(&HistoryFilter::default()).unwrap();
        assert_eq!(history.observations.len(), 2);
        let session = &history.observations[0];
        assert_eq!(session.money.api_equivalent_usd, Some(0.0));
        assert_eq!(session.tokens.unwrap().input, 100);
        assert!(!session.project.reconstructed || session.project.id.is_none());
        let legacy = &history.observations[1];
        assert_eq!(legacy.money.legacy_spent_usd, Some(2.0));
        assert!(legacy.at.is_none() && legacy.legacy);
        assert!(reopened.session_file(AgentKind::Omp, "sessão").unwrap().is_none());
        reopened.save_task_with_turn(&mut old, 0, &[turn(at, Some(2.0))]).unwrap();
        assert_eq!(reopened.usage_history(&HistoryFilter::default()).unwrap().observations.len(), 2);
    }
    let reopened = Store::open(&db).unwrap();
    old.turns += 1;
    reopened.save_task_with_turn(&mut old, 0, &[turn(at + Duration::days(1), Some(3.0))]).unwrap();
    assert_eq!(reopened.usage_history(&HistoryFilter::default()).unwrap().observations.len(), 3);
}

#[test]
fn historico_uso_purga_sem_reimportar_e_aceita_novo_uso_na_mesma_hora() {
    let tmp = tempfile::tempdir().unwrap();
    let db = tmp.path().join("av.db");
    let agent = AgentKind::Omp;
    let id = "sessão";
    let at = hour(Utc::now());
    let store = Store::open(&db).unwrap();
    let pricing = store.history_session_pricing().unwrap();
    let mut file = super::super::SessionFile { path: "/ausente/transcript.jsonl".into(), size: 100, mtime: 0, offset: 100,
        state: Default::default(), skipped: false, parent: None, root: None };
    let sample = |at, end, n| crate::session_stats::UsageSample { end, at, model: Some("modelo".into()), provider: None,
        plan: None, tokens: Some(TokenUsage { input: n, ..Default::default() }), reported_usd: Some(0.25) };
    fn save(store: &Store, pricing: &SessionPricing, file: &super::super::SessionFile, expected_offset: u64, samples: &[crate::session_stats::UsageSample]) {
        let update = SessionUpdate { expected_offset, after_legacy: None, reject_legacy: false, chunk_at: 0,
            fingerprint: "prefixo".into(), samples };
        store.save_indexed_session_chunk(AgentKind::Omp, "sessão", None, None, file, false, &HashMap::new(), &[], Some((pricing, update))).unwrap();
    }
    save(&store, &pricing, &file, 0, &[sample(at, 100, 100)]);
    let purge = UsagePurge { source: HistorySource::Sessions, from: at, to: at + Duration::hours(1), project: None, include_undated: false, confirm: true };
    assert_eq!(store.purge_usage(&purge).unwrap().observations, 1);
    drop(store);
    let store = Store::open(&db).unwrap();
    assert_eq!(store.history_session_cursor(agent, id).unwrap().unwrap().offset, 100);
    file.size = 200;
    file.offset = 200;
    save(&store, &pricing, &file, 100, &[sample(at, 100, 100), sample(at + Duration::minutes(59), 200, 25)]);
    save(&store, &pricing, &file, 100, &[sample(at, 100, 100), sample(at + Duration::minutes(59), 200, 25)]);
    let history = store.usage_history(&HistoryFilter::default()).unwrap();
    let [observed] = &history.observations[..] else { panic!("{history:?}") };
    assert_eq!(observed.at, Some(at));
    assert_eq!(observed.tokens.unwrap().input, 25);
    assert_eq!(observed.money.api_equivalent_usd, Some(0.25));
}
