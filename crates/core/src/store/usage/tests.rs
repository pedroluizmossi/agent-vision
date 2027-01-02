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
        attribution: UsageAttribution::default(), partial: false, origin: None }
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
        let session = history.observations.iter().find(|o| o.source == UsageSource::Session).unwrap();
        assert_eq!(session.money.api_equivalent_usd, Some(0.0));
        assert_eq!(session.tokens.unwrap().input, 100);
        assert!(!session.project.reconstructed || session.project.id.is_none());
        let legacy = history.observations.iter().find(|o| o.source == UsageSource::Task).unwrap();
        assert_eq!(legacy.money.legacy_spent_usd, Some(2.0));
        assert_eq!(legacy.at, old.finished_at, "o total legado fica no período original da tarefa");
        assert_eq!(legacy.active_seconds, Some(30.0));
        assert!(legacy.legacy);
        let rows = reopened.durable_usage(&HistoryFilter { source: HistorySource::Tasks, ..Default::default() }).unwrap();
        let [row] = &rows[..] else { panic!("{rows:?}") };
        assert_eq!((row.cost_usd, row.duration_s, row.tasks), (2.0, 30.0, 1));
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
fn historico_uso_data_o_legado_de_bancos_migrados_sem_data() {
    let tmp = tempfile::tempdir().unwrap();
    let db = tmp.path().join("av.db");
    let store = Store::open(&db).unwrap();
    let at = date("2025-02-03T12:00:00Z");
    let mut old = task(at, TaskStatus::Completed);
    old.cost_usd = Some(1.5);
    store.save_task(&old).unwrap();
    store.conn().execute_batch("DELETE FROM usage_attempts; DELETE FROM settings WHERE key IN ('usage_history_v1','comms_index_version');").unwrap();
    drop(store);
    let store = Store::open(&db).unwrap();
    // Como a migração anterior gravava: sem data na coluna nem no JSON.
    store.conn().execute_batch("UPDATE usage_observations SET at = NULL, data = json_set(data,'$.at',NULL,'$.active_seconds',NULL);
        DELETE FROM settings WHERE key = 'usage_history_legacy_at';").unwrap();
    assert!(store.durable_usage(&HistoryFilter::default()).unwrap().is_empty());
    drop(store);
    let store = Store::open(&db).unwrap();
    let rows = store.durable_usage(&HistoryFilter::default()).unwrap();
    let [row] = &rows[..] else { panic!("{rows:?}") };
    assert_eq!((row.day.as_str(), row.cost_usd, row.duration_s), ("2025-02-03", 1.5, 30.0));
}

#[test]
fn historico_uso_migra_sessoes_de_quem_assina_como_equivalente() {
    let tmp = tempfile::tempdir().unwrap();
    let db = tmp.path().join("av.db");
    let store = Store::open(&db).unwrap();
    let at = date("2025-02-03T12:00:00Z");
    let buckets = HashMap::from([(("2025-02-03T12".into(), "claude-opus-5-5".into()), crate::session_stats::UsageBucket {
        tokens: TokenUsage { input: 1_000_000, ..Default::default() }, first_at: Some(at), last_at: Some(at), ..Default::default()
    })]);
    let file = super::super::SessionFile { path: "/ausente/transcript.jsonl".into(), size: 100, mtime: 0, offset: 100,
        state: Default::default(), skipped: false, parent: None, root: None };
    store.save_session_chunk(AgentKind::ClaudeCode, "sessão", Some("/proj"), None, &file, false, &buckets, &[]).unwrap();
    let limits = serde_json::json!([{"agent": "claude_code", "limits": [], "updated_at": at}]);
    store.conn().execute("INSERT INTO settings (key, data) VALUES ('usage_limits', ?1)", [limits.to_string()]).unwrap();
    store.conn().execute_batch("DELETE FROM settings WHERE key IN ('usage_history_v1','comms_index_version');").unwrap();
    drop(store);
    let store = Store::open(&db).unwrap();
    let history = store.usage_history(&HistoryFilter::default()).unwrap();
    let [session] = &history.observations[..] else { panic!("{history:?}") };
    assert_eq!(session.money.spent_estimated_usd, None, "assinatura não vira gasto estimado");
    assert!(session.money.api_equivalent_usd.is_some_and(|usd| usd > 0.0));
    assert_eq!(session.money.subscription, Some(true));
}

#[test]
fn historico_uso_conta_tentativas_sem_uso_medido() {
    let store = Store::in_memory().unwrap();
    let at = date("2025-02-03T12:00:00Z");
    let mut measured = task(at, TaskStatus::Completed);
    store.save_task_with_turn(&mut measured, 0, &[turn(at, Some(1.0))]).unwrap();
    for _ in 0..2 {
        store.save_task(&task(at, TaskStatus::Failed)).unwrap();
    }
    let rows = store.durable_usage(&HistoryFilter { source: HistorySource::Tasks, ..Default::default() }).unwrap();
    assert_eq!(rows.iter().map(|r| r.tasks).sum::<u64>(), 3);
    assert_eq!(rows.iter().map(|r| r.failed).sum::<u64>(), 2);
    assert_eq!(rows.iter().map(|r| r.cost_usd).sum::<f64>(), 1.0);
    let model = HistoryFilter { source: HistorySource::Tasks, model: Some("modelo".into()), ..Default::default() };
    assert_eq!(store.durable_usage(&model).unwrap().iter().map(|r| r.tasks).sum::<u64>(), 1);
}

#[test]
fn historico_uso_sem_medida_conta_no_modelo_da_tarefa() {
    let store = Store::in_memory().unwrap();
    let at = date("2025-02-03T12:00:00Z");
    let mut asked = task(at, TaskStatus::Failed);
    asked.spec.model = Some("pedido".into());
    let mut used = asked.clone();
    used.id = Uuid::new_v4();
    used.model_used = Some("usado".into());
    for t in [&asked, &used, &task(at, TaskStatus::Cancelled)] { store.save_task(t).unwrap(); }
    let rows = store.durable_usage(&HistoryFilter { source: HistorySource::Tasks, ..Default::default() }).unwrap();
    let mut models: Vec<_> = rows.iter().map(|r| (r.model.as_deref(), r.tasks)).collect();
    models.sort_unstable();
    assert_eq!(models, [(None, 1), (Some("pedido"), 1), (Some("usado"), 1)]);
}

#[test]
fn recalculo_da_modelo_ao_turno_sem_ele_so_quando_a_tarefa_usou_um() {
    let store = Store::in_memory().unwrap();
    let at = date("2025-02-03T12:00:00Z");
    let named = |model: Option<&str>| TurnUsage { model: model.map(str::to_owned), ..turn(at, None) };
    let mut one = task(at, TaskStatus::Completed);
    store.save_task_with_turn(&mut one, 0, &[named(Some("a")), named(None)]).unwrap();
    let mut two = task(at, TaskStatus::Completed);
    store.save_task_with_turn(&mut two, 0, &[named(Some("a")), named(Some("b")), named(None)]).unwrap();
    let mut pricing = store.history_session_pricing().unwrap();
    pricing.custom.insert("a".into(), ModelPrice { input: 1.0, output: 1.0, cached: None, cache_write: None });
    store.recalculate_usage(&pricing).unwrap();
    assert_eq!(store.recalculate_usage(&pricing).unwrap(), UsageRecalculated::default());
    let rows = store.usage_history(&HistoryFilter::default()).unwrap().observations;
    let of = |id| rows.iter().filter(|r| r.task_id == Some(id)).collect::<Vec<_>>();
    assert!(of(one.id).iter().all(|r| r.model.as_deref() == Some("a") && r.money.spent_estimated_usd.is_some()));
    assert_eq!(of(two.id).iter().filter(|r| r.model.is_none()).count(), 1, "dois modelos: não dá para saber qual foi");
    let filter = HistoryFilter { model: Some("a".into()), ..Default::default() };
    assert_eq!(store.usage_history(&filter).unwrap().observations.len(), 3, "o filtro por modelo acha o turno corrigido");
}

#[test]
fn historico_uso_diz_quem_contou_para_ninguem_somar_duas_vezes() {
    let store = Store::in_memory().unwrap();
    let at = date("2025-02-03T12:00:00Z");
    let mut twice = task(at, TaskStatus::Failed);
    store.save_task_with_turn(&mut twice, 0, &[turn(at, Some(1.0)), turn(at + Duration::days(1), Some(1.0))]).unwrap();
    let unmeasured = task(at, TaskStatus::Failed);
    store.save_task(&unmeasured).unwrap();
    let ask = |subjects| store.durable_usage(&HistoryFilter { source: HistorySource::Tasks, subjects, ..Default::default() }).unwrap();
    assert!(ask(false).iter().all(|r| r.subjects.is_none()));
    let rows = ask(true);
    assert!(rows.iter().map(|r| r.tasks).sum::<u64>() == 3, "uma linha por dia: {rows:?}");
    let ids = |pick: fn(&crate::model::UsageSubjects) -> &Vec<String>| rows.iter().flat_map(|r| pick(r.subjects.as_ref().unwrap()).clone()).collect::<std::collections::BTreeSet<_>>();
    let expected = [twice.id, unmeasured.id].map(|id| id.to_string()).into_iter().collect();
    assert_eq!(ids(|s| &s.counted), expected);
    assert_eq!(ids(|s| &s.failed), expected);
}

#[test]
fn historico_uso_conta_canceladas_fora_das_falhas() {
    let store = Store::in_memory().unwrap();
    let at = date("2025-02-03T12:00:00Z");
    // Uma cancelada com uso medido e outra sem (as duas metades da consulta), mais uma falha.
    let mut measured = task(at, TaskStatus::Cancelled);
    store.save_task_with_turn(&mut measured, 0, &[turn(at, Some(1.0))]).unwrap();
    let unmeasured = task(at, TaskStatus::Cancelled);
    store.save_task(&unmeasured).unwrap();
    store.save_task(&task(at, TaskStatus::Failed)).unwrap();
    let rows = store.durable_usage(&HistoryFilter { source: HistorySource::Tasks, subjects: true, ..Default::default() }).unwrap();
    let ids: std::collections::BTreeSet<_> = rows.iter().flat_map(|r| r.subjects.clone().unwrap().cancelled).collect();
    assert_eq!(ids, [measured.id, unmeasured.id].map(|id| id.to_string()).into_iter().collect(), "os ids das canceladas");
    assert_eq!(rows.iter().map(|r| r.tasks).sum::<u64>(), 3);
    assert_eq!(rows.iter().map(|r| r.cancelled).sum::<u64>(), 2);
    assert_eq!(rows.iter().map(|r| r.failed).sum::<u64>(), 1, "cancelada não conta como falha");
}

#[test]
fn historico_uso_cancelar_na_fila_nao_toma_o_uso_da_sessao_retomada() {
    let store = Store::in_memory().unwrap();
    let pricing = store.history_session_pricing().unwrap();
    let at = hour(Utc::now()) - Duration::days(2);
    let file = super::super::SessionFile { path: "/ausente/transcript.jsonl".into(), size: 100, mtime: 0, offset: 100,
        state: Default::default(), skipped: false, parent: None, root: None };
    let samples = [crate::session_stats::UsageSample { end: 100, at, model: Some("modelo".into()), provider: None,
        plan: None, tokens: Some(TokenUsage { input: 7, ..Default::default() }), reported_usd: Some(0.1), origin: None }];
    let update = SessionUpdate { expected_offset: 0, after_legacy: None, reject_legacy: false, chunk_at: 0,
        fingerprint: "prefixo".into(), samples: &samples };
    store.save_indexed_session_chunk(AgentKind::ClaudeCode, "sessão", None, None, &file, false, &HashMap::new(), &[], Some((&pricing, update))).unwrap();
    let mut queued = task(Utc::now(), TaskStatus::Cancelled);
    queued.started_at = None;
    queued.session_id = Some("sessão".into());
    store.save_task(&queued).unwrap();
    let history = store.usage_history(&HistoryFilter { source: HistorySource::Sessions, ..Default::default() }).unwrap();
    assert_eq!(history.observations.len(), 1, "{history:?}");
}

#[test]
fn historico_uso_reabrir_tira_a_entrega_e_novo_aceite_atualiza_a_data() {
    let store = Store::in_memory().unwrap();
    let (item, project) = (Uuid::new_v4(), Uuid::new_v4());
    let at = date("2025-02-03T12:00:00Z");
    let mut work = task(at, TaskStatus::Completed);
    let mut late = turn(at + Duration::days(2), Some(5.0));
    late.attribution.work_item_id = Some(item);
    let mut early = turn(at, Some(1.0));
    early.attribution.work_item_id = Some(item);
    store.save_task_with_turn(&mut work, 0, &[early, late]).unwrap();
    let accepted = |store: &Store| store.usage_history(&HistoryFilter::default()).unwrap().deliveries;
    record_usage_acceptance(&store.conn(), item, project, at + Duration::hours(1)).unwrap();
    assert_eq!(accepted(&store).accepted_spent_usd, Some(1.0));
    clear_usage_acceptance(&store.conn(), item).unwrap();
    assert_eq!(accepted(&store).accepted_work_items, 0);
    record_usage_acceptance(&store.conn(), item, project, at + Duration::days(3)).unwrap();
    let deliveries = accepted(&store);
    assert_eq!((deliveries.accepted_work_items, deliveries.accepted_spent_usd), (1, Some(6.0)));
}

#[test]
fn historico_uso_purga_sem_reimportar_e_aceita_novo_uso_na_mesma_hora() {
    let tmp = tempfile::tempdir().unwrap();
    let db = tmp.path().join("av.db");
    let agent = AgentKind::Omp;
    let id = "sessão";
    // O corte da limpeza é o relógio: o uso antigo fica antes dele e o novo depois, na mesma hora. Perto da
    // virada, espera a hora seguinte (antes, o uso novo no minuto 59 caía antes do corte no último minuto).
    if hour(Utc::now() + Duration::seconds(5)) != hour(Utc::now()) {
        std::thread::sleep(std::time::Duration::from_secs(6));
    }
    let at = hour(Utc::now());
    let store = Store::open(&db).unwrap();
    let pricing = store.history_session_pricing().unwrap();
    let mut file = super::super::SessionFile { path: "/ausente/transcript.jsonl".into(), size: 100, mtime: 0, offset: 100,
        state: Default::default(), skipped: false, parent: None, root: None };
    let sample = |at, end, n| crate::session_stats::UsageSample { end, at, model: Some("modelo".into()), provider: None,
        plan: None, tokens: Some(TokenUsage { input: n, ..Default::default() }), reported_usd: Some(0.25), origin: None };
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
    let after_cut = Utc::now() + Duration::milliseconds(1);
    assert_eq!(hour(after_cut), at, "o uso novo cabe na mesma hora");
    save(&store, &pricing, &file, 100, &[sample(at, 100, 100), sample(after_cut, 200, 25)]);
    save(&store, &pricing, &file, 100, &[sample(at, 100, 100), sample(after_cut, 200, 25)]);
    let history = store.usage_history(&HistoryFilter::default()).unwrap();
    let [observed] = &history.observations[..] else { panic!("{history:?}") };
    assert_eq!(observed.at, Some(at));
    assert_eq!(observed.tokens.unwrap().input, 25);
    assert_eq!(observed.money.api_equivalent_usd, Some(0.25));
}

#[test]
fn recalcula_historico_reclassifica_assinatura_claude_e_preenche_precos_de_benchmarks() {
    let store = Store::in_memory().unwrap();
    let at = hour(Utc::now());
    let file = super::super::SessionFile {
        path: "/proj/sessao.jsonl".into(),
        size: 100,
        mtime: 0,
        offset: 100,
        state: Default::default(),
        skipped: false,
        parent: None,
        root: None,
    };

    // 1. Grava sessão antiga do Claude quando `claude_subscription` era falso (caiu em `spent`),
    //    e um modelo novo sem preço conhecido (ficou zerado).
    let old_pricing = store.history_session_pricing().unwrap();
    assert!(!old_pricing.claude_subscription);
    let samples = [
        crate::session_stats::UsageSample {
            end: 50,
            at,
            model: Some("claude-opus-5-5".into()),
            provider: None,
            plan: None,
            tokens: Some(TokenUsage { input: 1_000_000, output: 100_000, cached: 0, cache_write: 0 }),
            reported_usd: None,
            origin: None,
        },
        crate::session_stats::UsageSample {
            end: 100,
            at,
            model: Some("modelo-novo-aa".into()),
            provider: None,
            plan: None,
            tokens: Some(TokenUsage { input: 1_000_000, output: 0, cached: 0, cache_write: 0 }),
            reported_usd: None,
            origin: None,
        },
    ];
    let update = SessionUpdate {
        expected_offset: 0,
        after_legacy: None,
        reject_legacy: false,
        chunk_at: 0,
        fingerprint: "fp".into(),
        samples: &samples,
    };
    store
        .save_indexed_session_chunk(AgentKind::ClaudeCode, "s1", None, None, &file, false, &HashMap::new(), &[], Some((&old_pricing, update)))
        .unwrap();

    // Confere estado anterior: opus ficou em `spent` (~$6) e modelo-novo ficou sem preço.
    let before = store.usage_history(&HistoryFilter::default()).unwrap();
    assert_eq!(before.observations.len(), 2);
    let opus_before = before.observations.iter().find(|o| o.model.as_deref() == Some("claude-opus-5-5")).unwrap();
    assert!(opus_before.money.spent_estimated_usd.unwrap() > 0.0);
    assert_eq!(opus_before.money.api_equivalent_usd, None);

    // 2. Agora o cache dos benchmarks traz o preço de `modelo-novo-aa` e o Claude está em assinatura.
    let cache = crate::benchmarks::BenchmarkCache {
        fetched_at: Utc::now(),
        provider: crate::integrations::ProviderId::new("artificial-analysis").unwrap(),
        config: String::new(),
        models: vec![crate::benchmarks::ModelBenchmark {
            slug: "modelo-novo-aa".into(),
            name: "Modelo Novo AA".into(),
            intelligence_index: Some(60.0),
            price: Some(ModelPrice { input: 3.0, output: 15.0, cached: None, cache_write: None }),
            ..Default::default()
        }],
        truncated: false,
    };
    store.set_setting(crate::benchmarks::CACHE_KEY, &serde_json::to_string(&cache).unwrap()).unwrap();

    let mut new_pricing = store.history_session_pricing().unwrap();
    new_pricing.claude_subscription = true;

    let report = store.recalculate_usage(&new_pricing).unwrap();
    assert_eq!(report, UsageRecalculated { updated: 2, reclassified: 1, repriced: 1 });

    // Idempotente: rodar de novo não muda nada.
    assert_eq!(store.recalculate_usage(&new_pricing).unwrap(), UsageRecalculated::default());

    let after = store.usage_history(&HistoryFilter::default()).unwrap();
    let opus_after = after.observations.iter().find(|o| o.model.as_deref() == Some("claude-opus-5-5")).unwrap();
    assert_eq!(opus_after.money.spent_estimated_usd, None);
    assert_eq!(opus_after.money.api_equivalent_usd, Some(6.0));
    assert_eq!(opus_after.money.subscription, Some(true));

    let novo_after = after.observations.iter().find(|o| o.model.as_deref() == Some("modelo-novo-aa")).unwrap();
    assert_eq!(novo_after.money.spent_estimated_usd, None);
    assert_eq!(novo_after.money.api_equivalent_usd, Some(3.0));
}

#[test]
fn historico_uso_soma_o_gasto_por_tarefa_feature_e_epico() {
    let store = Store::in_memory().unwrap();
    let at = date("2025-02-03T12:00:00Z");
    let (epic, feature, first_item, second_item) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
    let mut a = task(at, TaskStatus::Completed);
    let mut b = task(at, TaskStatus::Completed);
    let mut avulsa = task(at, TaskStatus::Completed);
    let mut first = turn(at, Some(2.0));
    first.attribution = UsageAttribution { work_item_id: Some(first_item), feature_id: Some(feature), epic_id: Some(epic) };
    let mut second = turn(at, Some(3.0));
    second.attribution = UsageAttribution { work_item_id: Some(second_item), feature_id: Some(feature), epic_id: Some(epic) };
    store.save_task_with_turn(&mut a, 0, &[first]).unwrap();
    store.save_task_with_turn(&mut b, 0, &[second]).unwrap();
    store.save_task_with_turn(&mut avulsa, 0, &[turn(at, Some(7.0))]).unwrap();

    let work = store.usage_history(&HistoryFilter::default()).unwrap().work;
    let spent = |id: Uuid| work.iter().find(|w| w.id == id).map(|w| (w.kind, w.spent_usd, w.observations));
    use crate::work::WorkKind;
    assert_eq!(spent(epic), Some((WorkKind::Epic, Some(5.0), 2)));
    assert_eq!(spent(feature), Some((WorkKind::Feature, Some(5.0), 2)));
    assert_eq!(spent(second_item), Some((WorkKind::Task, Some(3.0), 1)));
    assert_eq!(work.len(), 4, "a execução avulsa não entra no planejamento");
    assert_eq!(work.last().map(|w| w.spent_usd), Some(Some(2.0)), "do maior gasto para o menor");
}

#[test]
fn mesclar_depois_nao_muda_o_resultado_da_execucao() {
    let store = Store::in_memory().unwrap();
    let mut work = task(Utc::now(), TaskStatus::Review);
    let filter = HistoryFilter { source: HistorySource::Tasks, ..Default::default() };
    for status in [TaskStatus::Review, TaskStatus::Completed] {
        work.status = status;
        store.save_task(&work).unwrap();
        for result in [TaskStatus::Review, TaskStatus::Completed] {
            let history = store.usage_history(&HistoryFilter { result: Some(result), ..filter.clone() }).unwrap();
            assert_eq!(history.deliveries.completed_executions, 1, "{status:?} filtrado por {result:?}");
        }
    }
}

#[test]
fn recalculo_do_acumulado_so_muda_o_que_os_eventos_provam() {
    use crate::model::{EventKind, TaskEvent};
    let store = Store::in_memory().unwrap();
    let tokens = TokenUsage { input: 1_000_000, output: 0, cached: 1_000_000, cache_write: 0 };
    let add = |terminal: bool, totals: [f64; 2]| {
        let mut t = task(Utc::now(), TaskStatus::Completed);
        t.session_id = Some(format!("s-{}", t.id));
        let mut events = vec![EventKind::SessionStarted { session_id: t.session_id.clone().unwrap(), model: None, commands: Vec::new(), command_details: Vec::new() }];
        for (i, total) in totals.into_iter().enumerate() {
            if terminal && i == 1 { events.push(EventKind::Terminal { open: true }); }
            events.push(EventKind::Result { text: None, is_error: false, cost_usd: Some(total), duration_ms: None, tokens: Some(tokens),
                model: None, stop: None, by_model: Vec::new(), cumulative: Default::default() });
            let mut u = turn(Utc::now(), Some(total));
            u.model = Some("claude-opus-5-5".into());
            u.tokens = Some(tokens);
            t.turns = i as u32 + 1;
            t.cost_usd = Some(t.cost_usd.unwrap_or(0.0) + total);
            store.save_task_with_turn(&mut t, 0, &[u]).unwrap();
        }
        let events: Vec<_> = events.into_iter().enumerate().map(|(i, kind)| TaskEvent { task_id: t.id, seq: i as u64 + 1, ts: Utc::now(), kind }).collect();
        store.append_events(&events).unwrap();
        t.id
    };
    // Um milhão de tokens do cache custa US$ 0,20 no modelo: é a diferença, não o total.
    let proven = add(false, [5.0, 5.2]);
    let terminal = add(true, [5.0, 5.2]);
    let per_turn = add(false, [0.2, 0.2]);
    let before = store.events(proven, None).unwrap();
    let run = || {
        let conn = store.conn();
        conn.execute("DELETE FROM settings WHERE key = 'usage_cumulative_v1'", []).unwrap();
        cumulative::repair(&conn).unwrap();
    };
    run();
    let get = |id| store.get_task(id).unwrap().unwrap();
    assert!((get(proven).cost_usd.unwrap() - 5.2).abs() < 1e-9);
    assert_eq!(get(proven).meter.unwrap().cost_usd, Some(5.2));
    assert_eq!((get(terminal).cost_usd, get(terminal).cost_estimated), (Some(10.2), true));
    assert_eq!(get(per_turn).cost_usd, Some(0.4));
    let spent: f64 = store.usage_history(&HistoryFilter::default()).unwrap().observations.iter()
        .filter(|o| o.task_id == Some(proven)).filter_map(|o| o.money.spent_reported_usd).sum();
    assert!((spent - 5.2).abs() < 1e-9);
    let after = store.events(proven, None).unwrap();
    assert_eq!(before.iter().map(|e| e.ts).collect::<Vec<_>>(), after.iter().map(|e| e.ts).collect::<Vec<_>>());
    // De novo não muda: as diferenças já não parecem acumuladas.
    run();
    assert!((get(proven).cost_usd.unwrap() - 5.2).abs() < 1e-9);
}

#[test]
fn historico_uso_agrupa_por_dia_local_agent_e_modelo() {
    let store = Store::in_memory().unwrap();
    // 02:30 UTC é 23:30 do dia anterior em UTC-3.
    let late = date("2026-11-24T02:30:00Z");
    let early = date("2026-11-24T01:00:00Z");
    store.save_task_with_turn(&mut task(late, TaskStatus::Completed), 0, &[turn(late, Some(1.0))]).unwrap();
    store.save_task_with_turn(&mut task(early, TaskStatus::Failed), 0, &[turn(early, Some(0.5))]).unwrap();
    let afternoon = date("2026-11-24T15:00:00Z");
    let mut other = turn(afternoon, Some(0.25));
    other.model = None;
    store.save_task_with_turn(&mut task(afternoon, TaskStatus::Completed), 0, &[other]).unwrap();
    let old = date("2026-10-01T15:00:00Z");
    store.save_task_with_turn(&mut task(old, TaskStatus::Completed), 0, &[turn(old, Some(9.0))]).unwrap();

    let filter = |tz| HistoryFilter {
        source: HistorySource::Tasks, from: Some(date("2026-11-20T00:00:00Z")), tz_offset: Some(tz), ..Default::default()
    };
    let rows = store.durable_usage(&filter(-180)).unwrap();
    let [first, second] = &rows[..] else { panic!("{rows:?}") };
    assert_eq!((first.day.as_str(), first.agent, first.model.as_deref()), ("2026-11-23", Some(AgentKind::ClaudeCode), Some("modelo")));
    assert_eq!((first.tasks, first.failed), (2, 1));
    assert!((first.cost_usd - 1.5).abs() < 1e-9);
    assert_eq!((second.day.as_str(), second.model.as_deref()), ("2026-11-24", None));

    let utc = store.durable_usage(&filter(0)).unwrap();
    assert!(utc.iter().all(|r| r.day == "2026-11-24"), "{utc:?}");
}

#[test]
fn historico_uso_separa_o_custo_estimado() {
    let store = Store::in_memory().unwrap();
    let at = date("2026-11-24T15:00:00Z");
    let mut estimated = turn(at, None);
    estimated.money = UsageMoney { spent_estimated_usd: Some(0.4), ..Default::default() };
    store.save_task_with_turn(&mut task(at, TaskStatus::Completed), 0, &[estimated]).unwrap();
    let later = at + Duration::hours(1);
    store.save_task_with_turn(&mut task(later, TaskStatus::Completed), 0, &[turn(later, Some(0.1))]).unwrap();
    let rows = store.durable_usage(&HistoryFilter { source: HistorySource::Tasks, ..Default::default() }).unwrap();
    let [row] = &rows[..] else { panic!("{rows:?}") };
    assert!((row.cost_usd - 0.5).abs() < 1e-9);
    assert!((row.estimated_usd - 0.4).abs() < 1e-9);
}
