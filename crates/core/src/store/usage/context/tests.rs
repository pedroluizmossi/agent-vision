use super::*;
use crate::model::EventKind;
use crate::turn_context::{ContextBreak, ContextGroup, ContextParts, Meter};

fn task(store: &Store, turns: u32, project: &str) -> Task {
    let task: Task = serde_json::from_value(serde_json::json!({
        "id": Uuid::new_v4(), "agent": "claude_code", "cwd": project, "prompt": "pedido", "title": "Título", "status": "completed",
        "created_at": Utc::now(), "turns": turns, "session_id": "s1", "model_used": "opus",
    })).unwrap();
    store.save_task(&task).unwrap();
    task
}

fn save(store: &Store, task: &mut Task, turn: u32, used: &[u64]) {
    task.turns = turn;
    let mut meter = Meter::default();
    for used in used { meter.measured(*used); }
    let groups = vec![ContextGroup::new("skills", "Skills", 7, [("revisar".to_owned(), 7)])];
    let row = meter.take(task, Some(1000), None).unwrap();
    store.save_turn_context(task, row, u64::from(turn) * 10).unwrap();
    store.save_context_groups(task.id, turn, u64::from(turn) * 10, &groups).unwrap();
}

fn old_log(store: &Store, task: &Task, ends: &[u64]) {
    let mut kinds = Vec::new();
    for used in ends {
        kinds.extend([EventKind::Status { status: TaskStatus::Running, cancelled_by: None },
            EventKind::SessionStarted { session_id: "s1".into(), model: None, commands: vec![], command_details: vec![] },
            EventKind::Context { used: Some(*used), window: Some(1000) }, EventKind::Status { status: TaskStatus::Completed, cancelled_by: None }]);
    }
    let events: Vec<TaskEvent> = kinds.into_iter().enumerate().map(|(i, kind)| TaskEvent { task_id: task.id, seq: i as u64 + 1, ts: Utc::now(), kind }).collect();
    store.append_events(&events).unwrap();
}

fn history(store: &Store, task: Option<Uuid>) -> ContextHistory { store.context_history(&HistoryFilter::default(), task, ContextParts::All, |_| true).unwrap() }

fn purge(store: &Store) {
    let now = Utc::now();
    store.purge_usage(&UsagePurge { source: HistorySource::Tasks, from: now - Duration::hours(1), to: now + Duration::hours(1), project: None,
        include_undated: false, confirm: true }).unwrap();
}

#[test]
fn serie_de_uma_tarefa_e_lista_das_que_mais_crescem() {
    let store = Store::in_memory().unwrap();
    let (mut small, mut big) = (task(&store, 1, "/a"), task(&store, 1, "/b"));
    for (turn, used) in [(1, 100), (2, 120)] { save(&store, &mut small, turn, &[used]); }
    for (turn, used) in [(1, 100), (2, 600), (3, 650)] { save(&store, &mut big, turn, &[used, used]); }
    let all = history(&store, None);
    assert_eq!(all.tasks.iter().map(|t| (t.task_id, t.growth, t.largest_growth, t.turns)).collect::<Vec<_>>(), [(big.id, Some(550), Some(500), 3), (small.id, Some(20), Some(20), 2)]);
    assert!(all.turns.is_empty() && !all.more_tasks);
    assert_eq!(all.tasks[0].title.as_deref(), Some("Título"));

    let one = history(&store, Some(big.id));
    assert_eq!(one.turns.iter().map(|t| (t.context.turn, t.growth, t.break_reason)).collect::<Vec<_>>(),
        [(1, None, Some(ContextBreak::First)), (2, Some(500), None), (3, Some(50), None)]);
    assert_eq!(one.turns[0].context.groups.as_ref().unwrap()[0].items[0].name, "revisar");
    assert_eq!(one.tasks.len(), 1);

    let page = store.context_history(&HistoryFilter { limit: Some(1), ..Default::default() }, None, ContextParts::All, |_| true).unwrap();
    assert_eq!((page.tasks.len(), page.more_tasks), (1, true));
}

#[test]
fn a_conversa_le_so_a_composicao_do_ultimo_turno() {
    let store = Store::in_memory().unwrap();
    let mut t = task(&store, 1, "/a");
    for (turn, used) in [(1, 100), (2, 120), (3, 150)] { save(&store, &mut t, turn, &[used]); }
    let filled = |parts, filter: &HistoryFilter| -> Vec<(u32, bool)> {
        store.context_history(filter, Some(t.id), parts, |_| true).unwrap().turns.iter().map(|t| (t.context.turn, t.context.groups.is_some())).collect()
    };
    let all = HistoryFilter::default();
    assert_eq!(filled(ContextParts::All, &all), [(1, true), (2, true), (3, true)]);
    assert_eq!(filled(ContextParts::Last, &all), [(1, false), (2, false), (3, true)]);
    // Sem composição no último, ela não vem de um turno de antes.
    store.conn().execute("UPDATE usage_context SET parts = NULL WHERE turn = 3", []).unwrap();
    assert_eq!(filled(ContextParts::Last, &all), [(1, false), (2, false), (3, false)]);
    assert!(store.context_history(&all, None, ContextParts::Last, |_| true).unwrap().turns.is_empty());
}

#[test]
fn o_recorte_de_espaco_deixa_so_os_projetos_dele() {
    let store = Store::in_memory().unwrap();
    for path in ["/a", "/b"] {
        store.conn().execute("INSERT INTO projects (id, path, data) VALUES (?1, ?2, '{}')", params![Uuid::new_v4().to_string(), path]).unwrap();
        save(&store, &mut task(&store, 1, path), 1, &[100]);
    }
    save(&store, &mut task(&store, 1, "/solta"), 1, &[100]);
    let paths = |inside: &dyn Fn(Option<&str>) -> bool| -> Vec<Option<String>> {
        store.context_history(&HistoryFilter::default(), None, ContextParts::All, |p| inside(p.path.as_deref())).unwrap().tasks.into_iter().map(|t| t.project.path).collect()
    };
    assert_eq!(paths(&|path| path == Some("/b")), [Some("/b".to_owned())]);
    assert_eq!(paths(&|path| path.is_none()), [None]);
}

#[test]
fn o_periodo_compara_com_o_turno_de_antes_dele() {
    let store = Store::in_memory().unwrap();
    let mut t = task(&store, 1, "/a");
    save(&store, &mut t, 1, &[100]);
    std::thread::sleep(std::time::Duration::from_millis(2));
    let from = Utc::now();
    save(&store, &mut t, 2, &[140]);
    let period = store.context_history(&HistoryFilter { from: Some(from), ..Default::default() }, Some(t.id), ContextParts::All, |_| true).unwrap();
    assert_eq!(period.turns.iter().map(|t| (t.context.turn, t.growth)).collect::<Vec<_>>(), [(2, Some(40))]);
}

#[test]
fn o_mesmo_turno_gravado_de_novo_soma_sem_perder_o_inicio_nem_o_pico() {
    let store = Store::in_memory().unwrap();
    let mut t = task(&store, 1, "/a");
    save(&store, &mut t, 1, &[10, 900, 50]);
    save(&store, &mut t, 1, &[60, 70]);
    let row = history(&store, Some(t.id)).turns.remove(0).context;
    assert_eq!((row.start, row.peak, row.end, row.measures), (Some(10), Some(900), Some(70), Some(5)));
    // Em outra sessão, as medidas da antiga não entram.
    t.session_id = Some("s2".into());
    save(&store, &mut t, 1, &[5]);
    let row = history(&store, Some(t.id)).turns.remove(0).context;
    assert_eq!((row.start, row.peak, row.measures, row.session_id.as_deref()), (Some(5), Some(5), Some(1), Some("s2")));
}

#[test]
fn voltar_a_conversa_entre_dois_turnos_nao_parece_economia() {
    let store = Store::in_memory().unwrap();
    let mut t = task(&store, 1, "/a");
    save(&store, &mut t, 1, &[500]);
    let rewound = serde_json::from_value(serde_json::json!({ "task_id": t.id, "seq": 12, "ts": Utc::now(), "type": "rewound", "to": 3, "files": [] }));
    store.append_events(&[rewound.unwrap()]).unwrap();
    save(&store, &mut t, 2, &[90]);
    assert_eq!(history(&store, Some(t.id)).turns[1].break_reason, Some(ContextBreak::Rewritten));
}

#[test]
fn o_log_antigo_que_entra_depois_do_turno_seguinte_nao_esconde_a_volta() {
    let store = Store::in_memory().unwrap();
    let mut t = task(&store, 1, "/a");
    old_log(&store, &t, &[500]);
    let status = |status| EventKind::Status { status, cancelled_by: None };
    let rewound = serde_json::from_value(serde_json::json!({ "type": "rewound", "to": 1, "files": [] })).unwrap();
    let later = [rewound, status(TaskStatus::Running), EventKind::Context { used: Some(90), window: Some(1000) }, status(TaskStatus::Completed)];
    let later: Vec<_> = later.into_iter().enumerate().map(|(i, kind)| TaskEvent { task_id: t.id, seq: i as u64 + 10, ts: Utc::now(), kind }).collect();
    store.append_events(&later).unwrap();
    // O turno 2 acaba antes de o preenchimento chegar à tarefa: ainda não há com o que o comparar.
    save(&store, &mut t, 2, &[90]);
    store.save_task(&t).unwrap();
    assert_eq!(store.backfill_turn_context().unwrap(), 1);
    let rows = history(&store, Some(t.id)).turns;
    assert_eq!(rows.iter().map(|t| (t.context.end, t.growth, t.break_reason)).collect::<Vec<_>>(),
        [(Some(500), None, Some(ContextBreak::First)), (Some(90), None, Some(ContextBreak::Rewritten))]);
    assert!(rows[1].context.groups.is_some() && !rows[1].context.reconstructed, "o resto da linha continua");
}

#[test]
fn a_composicao_que_chega_tarde_so_entra_na_linha_que_a_pediu() {
    let store = Store::in_memory().unwrap();
    let mut t = task(&store, 1, "/a");
    let late = [ContextGroup::new("messages", "Messages", 1, [])];
    save(&store, &mut t, 1, &[100]);
    // Outra resposta do mesmo turno já trocou a linha.
    store.save_context_groups(t.id, 1, 9, &late).unwrap();
    assert_eq!(history(&store, Some(t.id)).turns[0].context.groups.as_ref().unwrap()[0].name, "Skills");
    purge(&store);
    store.save_context_groups(t.id, 1, 10, &late).unwrap();
    assert!(history(&store, None).tasks.is_empty(), "a linha limpa não volta");
}

#[test]
fn o_contexto_sobrevive_a_tarefa_e_limpar_o_historico_o_apaga() {
    let store = Store::in_memory().unwrap();
    let mut t = task(&store, 1, "/a");
    save(&store, &mut t, 1, &[100]);
    store.delete_task(t.id).unwrap();
    let kept = history(&store, None);
    assert_eq!((kept.tasks.len(), kept.tasks[0].title.as_deref()), (1, None));
    let now = Utc::now();
    let sessions = UsagePurge { source: HistorySource::Sessions, from: now - Duration::hours(1), to: now + Duration::hours(1), project: None, include_undated: false, confirm: true };
    store.purge_usage(&sessions).unwrap();
    assert_eq!(history(&store, None).tasks.len(), 1, "limpar só as sessões não mexe nas tarefas");
    purge(&store);
    assert!(history(&store, None).tasks.is_empty());
}

#[test]
fn o_log_antigo_entra_uma_vez_e_o_que_foi_limpo_nao_volta() {
    let store = Store::in_memory().unwrap();
    let mut t = task(&store, 3, "/a");
    old_log(&store, &t, &[100, 250, 300]);
    // O turno 3 já tem a linha do `Runner`, que sabe mais.
    save(&store, &mut t, 3, &[280, 300]);
    assert_eq!(store.backfill_turn_context().unwrap(), 2);
    let rows = history(&store, Some(t.id)).turns;
    assert_eq!(rows.iter().map(|t| (t.context.turn, t.growth, t.context.reconstructed, t.context.start)).collect::<Vec<_>>(),
        [(1, None, true, None), (2, Some(150), true, None), (3, Some(50), false, Some(280))]);
    purge(&store);
    store.conn().execute("DELETE FROM settings WHERE key = ?1", [DONE]).unwrap();
    assert_eq!(store.backfill_turn_context().unwrap(), 0, "a limpeza vale também para quem recomeça");
    assert!(history(&store, None).tasks.is_empty());
    store.conn().execute("DELETE FROM usage_purges", []).unwrap();
    assert_eq!(store.backfill_turn_context().unwrap(), 0, "uma vez por banco");
}

#[test]
fn o_csv_ganha_linhas_e_colunas_no_fim_sem_mudar_as_de_antes() {
    let store = Store::in_memory().unwrap();
    let mut t = task(&store, 1, "/a");
    save(&store, &mut t, 1, &[100]);
    save(&store, &mut t, 2, &[130]);
    let csv = store.usage_export(&HistoryFilter::default(), ';').unwrap();
    let lines: Vec<&str> = csv.lines().collect();
    assert!(lines[0].starts_with("kind;source;at_utc;day;") && lines[0].contains(";legacy;partial;context_start;context_peak;context_end;"));
    let columns = lines[0].split(';').count();
    assert!(lines.iter().all(|l| l.split(';').count() == columns), "{csv}");
    assert!(lines[1].starts_with("attempt;task;") && lines[1].ends_with(&";".repeat(13)) && lines[0].ends_with(";context_groups;origin"));
    assert_eq!(lines.iter().filter(|l| l.starts_with("context;task;")).count(), 2);
    assert!(lines[2].contains(";130;130;130;30;;1000;;1;0;;false;") && lines[2].ends_with(r#""{""skills"":7}";"#), "{}", lines[2]);
}
