use super::*;

fn task(turns: u32, status: &str) -> Task {
    serde_json::from_value(serde_json::json!({
        "id": Uuid::nil(), "agent": "claude_code", "cwd": "/proj", "prompt": "oi", "status": status, "created_at": "2026-12-25T10:00:00Z",
        "turns": turns, "session_id": "s1", "model_used": "modelo",
    })).unwrap()
}

fn row(meter: &mut Meter) -> TurnContext {
    meter.take(&task(1, "running"), Some(200_000), Some(160_000), None).expect("houve medida")
}

#[test]
fn varias_medidas_guardam_inicio_pico_fim_e_quantas_foram() {
    let mut meter = Meter::default();
    meter.session("s1");
    for used in [10, 50, 30] { meter.measured(used); }
    let row = row(&mut meter);
    assert_eq!((row.start, row.peak, row.end, row.measures), (Some(10), Some(50), Some(30), Some(3)));
    assert_eq!((row.window, row.limit, row.session_id.as_deref(), row.model.as_deref()), (Some(200_000), Some(160_000), Some("s1"), Some("modelo")));
    assert!(row.compactions.is_empty() && !row.reconstructed);
    assert!(!meter.seen(), "a linha do turno sai uma vez");
}

#[test]
fn a_compactacao_conta_no_pico_e_o_tamanho_dela_nao_e_outra_chamada() {
    let mut meter = Meter::default();
    meter.measured(100);
    meter.compacted(Some(180), Some(20));
    // O Claude Code repete o tamanho de depois como medida.
    meter.measured(20);
    meter.measured(35);
    let row = row(&mut meter);
    assert_eq!((row.start, row.peak, row.end, row.measures), (Some(100), Some(180), Some(35), Some(2)));
    assert_eq!(row.compactions, [ContextCompaction { before: Some(180), after: Some(20) }]);
}

#[test]
fn depois_de_uma_compactacao_sem_medida_o_fim_fica_nulo() {
    let mut meter = Meter::default();
    meter.measured(100);
    meter.compacted(Some(120), None);
    let row = row(&mut meter);
    assert_eq!((row.start, row.peak, row.end), (Some(100), Some(120), None));
}

#[test]
fn sem_medida_nao_ha_linha() {
    let mut meter = Meter::default();
    meter.session("s1");
    assert_eq!(meter.take(&task(1, "failed"), Some(200_000), None, None), None);
}

#[test]
fn outra_sessao_no_meio_do_turno_recomeca_a_conta() {
    let mut meter = Meter::default();
    meter.session("s1");
    meter.measured(900);
    meter.session("s1");
    assert!(meter.seen(), "a mesma sessão de novo não apaga nada");
    meter.session("s2");
    meter.measured(40);
    let row = row(&mut meter);
    assert_eq!((row.start, row.peak, row.measures, row.session_id.as_deref()), (Some(40), Some(40), Some(1), Some("s2")));
}

fn turn(turn: u32, session: &str, end: u64) -> TurnContext {
    TurnContext { session_id: Some(session.into()), end: Some(end), ..blank(&task(9, "completed"), turn, Utc::now()) }
}

#[test]
fn crescimento_e_o_fim_menos_o_fim_anterior_e_a_quebra_diz_o_motivo() {
    let compare = |previous: Option<&TurnContext>, context: TurnContext| {
        let t = ContextTurn::after(previous, context);
        (t.growth, t.break_reason)
    };
    let first = turn(1, "s1", 100);
    assert_eq!(compare(None, first.clone()), (None, Some(ContextBreak::First)));
    assert_eq!(compare(Some(&first), turn(2, "s1", 130)), (Some(30), None));
    assert_eq!(compare(Some(&first), turn(2, "s1", 90)), (Some(-10), None));
    assert_eq!(compare(Some(&first), turn(2, "s2", 30)), (None, Some(ContextBreak::Session)));
    let compacted = TurnContext { compactions: vec![ContextCompaction { before: None, after: None }], rewritten: true, ..turn(2, "s1", 30) };
    assert_eq!(compare(Some(&first), compacted), (None, Some(ContextBreak::Compacted)));
    assert_eq!(compare(Some(&first), TurnContext { rewritten: true, ..turn(2, "s1", 30) }), (None, Some(ContextBreak::Rewritten)));
    // O turno 2 ficou sem medida: o 3 não se compara com o 1.
    assert_eq!(compare(Some(&first), turn(3, "s1", 130)), (None, Some(ContextBreak::Gap)));
    assert_eq!(compare(None, turn(2, "s1", 130)), (None, Some(ContextBreak::Gap)));
    assert_eq!(compare(Some(&TurnContext { end: None, ..first.clone() }), turn(2, "s1", 130)), (None, Some(ContextBreak::Gap)));
    assert_eq!(compare(Some(&TurnContext { session_id: None, ..first }), turn(2, "s1", 130)), (None, Some(ContextBreak::Gap)));
}

fn log(kinds: &[serde_json::Value]) -> Vec<TaskEvent> {
    kinds.iter().enumerate().map(|(i, kind)| {
        let mut event = serde_json::json!({ "task_id": Uuid::nil(), "seq": i + 1, "ts": "2026-12-26T10:00:00Z" });
        event.as_object_mut().unwrap().extend(kind.as_object().unwrap().clone());
        serde_json::from_value(event).unwrap()
    }).collect()
}

fn status(status: &str) -> serde_json::Value { serde_json::json!({ "type": "status", "status": status }) }
fn context(used: u64) -> serde_json::Value { serde_json::json!({ "type": "context", "used": used, "window": 1000 }) }
fn session(id: &str) -> serde_json::Value { serde_json::json!({ "type": "session_started", "session_id": id, "model": null }) }
fn compacted(before: Option<u64>, after: Option<u64>) -> serde_json::Value { serde_json::json!({ "type": "compacted", "before": before, "after": after }) }

#[test]
fn o_log_antigo_vira_linhas_marcadas_com_o_que_ele_sabe() {
    let events = log(&[
        status("running"), session("s1"), context(100), status("waiting"), status("completed"),
        // Sem medida: o turno conta, e fica sem linha.
        status("running"), status("failed"),
        status("running"), compacted(Some(700), Some(50)), context(80), status("cancelled"),
        status("running"), session("s2"), context(40), status("completed"),
    ]);
    let models = HashMap::from([(1, "opus".to_owned())]);
    let rows = reconstruct(&task(4, "completed"), &events, &models);
    let seen: Vec<_> = rows.iter().map(|(r, seq)| (r.turn, r.session_id.as_deref(), r.peak, r.end, r.compactions.len(), r.rewritten, *seq)).collect();
    assert_eq!(seen, [(1, Some("s1"), Some(100), Some(100), 0, false, 4), (3, Some("s1"), Some(700), Some(80), 1, true, 11), (4, Some("s2"), Some(40), Some(40), 0, false, 15)]);
    assert!(rows.iter().all(|(r, _)| r.reconstructed && r.start.is_none() && r.measures.is_none() && r.window == Some(1000)));
    assert_eq!((rows[0].0.model.as_deref(), rows[1].0.model.as_deref()), (Some("opus"), None));
}

#[test]
fn log_que_nao_bate_com_os_turnos_da_tarefa_fica_de_fora() {
    let events = log(&[status("running"), context(100), status("completed")]);
    assert_eq!(reconstruct(&task(1, "completed"), &events, &HashMap::new()).len(), 1);
    assert!(reconstruct(&task(2, "completed"), &events, &HashMap::new()).is_empty(), "um turno foi cancelado na fila: não se sabe qual é este");
    assert_eq!(reconstruct(&task(2, "queued"), &events, &HashMap::new()).len(), 1, "o segundo ainda espera na fila");
}

#[test]
fn compactacao_sem_o_tamanho_de_depois_nao_ganha_um_fim_no_passado() {
    let events = log(&[status("running"), compacted(Some(900), None), context(880), status("completed")]);
    let rows = reconstruct(&task(1, "completed"), &events, &HashMap::new());
    assert_eq!((rows[0].0.peak, rows[0].0.end), (Some(900), None));
}
