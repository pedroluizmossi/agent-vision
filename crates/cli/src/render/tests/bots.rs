use crate::render::*;
use av_core::schedules::{Recurrence, Schedule, ScheduleTarget};
use chrono::Duration;

fn now() -> DateTime<Utc> {
    "2026-12-06T12:00:00Z".parse().unwrap()
}

fn bot(n: u128, name: &str, paused: bool) -> av_core::bots::Bot {
    serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(n << 96), "name": name, "paused": paused,
        "created_at": now(), "updated_at": now(),
    }))
    .unwrap()
}

fn task(n: u128, status: TaskStatus, source: Option<&str>, title: Option<&str>, minutes_ago: i64) -> Task {
    let mut t: Task = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(n << 96), "agent": "claude_code", "prompt": "revise\no PR", "cwd": "/p",
        "status": status, "created_at": now(), "started_at": null, "finished_at": null,
        "exit_code": null, "session_id": null, "cost_usd": null, "summary": null, "retry_of": null
    }))
    .unwrap();
    t.created_at = now() - Duration::minutes(minutes_ago);
    if let Some(source) = source {
        t.meta.insert("bot.source".into(), source.into());
    }
    t.title = title.map(Into::into);
    t
}

fn schedule(n: u128, name: &str, enabled: bool, recurrence: Recurrence, target: ScheduleTarget) -> Schedule {
    Schedule {
        id: Uuid::from_u128(n << 96),
        name: name.into(),
        enabled,
        recurrence,
        target,
        catch_up: false,
        skip_if_running: true,
        next_run: Some(now() + Duration::hours(3)),
        last_run: None,
        last_task: None,
        last_status: None,
        last_workflow: None,
        last_workflow_status: None,
        last_error: None,
        created_at: now(),
        updated_at: now(),
    }
}

#[test]
fn tempo_relativo_no_passado_e_no_futuro() {
    assert_eq!(relative(now() + Duration::seconds(20), now()), "agora");
    assert_eq!(relative(now() - Duration::minutes(5), now()), "há 5 min");
    assert_eq!(relative(now() + Duration::hours(2), now()), "em 2 h");
    assert_eq!(relative(now() - Duration::days(3), now()), "há 3 d");
}

#[test]
fn lista_de_bots_mostra_estado_contagens_e_datas() {
    let summary = |bot, running, last: Option<i64>, next: Option<i64>| av_core::bots::BotSummary {
        bot,
        running,
        last_run: last.map(|m| now() - Duration::minutes(m)),
        next_schedule: next.map(|h| now() + Duration::hours(h)),
        recent: Vec::new(),
    };
    let list = [summary(bot(0xab, "Revisor", false), 2, Some(10), Some(3)), summary(bot(0xcd, "Docs", true), 0, None, None)];
    let text = bots_text(&list, now(), false);
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines[0], "NOME     ESTADO   RODANDO  ÚLTIMA     PRÓXIMA AGENDA  ID");
    assert_eq!(lines[1], "Revisor  ativo          2  há 10 min  em 3 h          000000ab");
    assert_eq!(lines[2], "Docs     pausado        0  -          -               000000cd");
    assert!(bots_text(&[], now(), false).starts_with("nenhum bot"));
}

#[test]
fn execucoes_do_bot_mostram_origem_e_titulo() {
    let list = [
        task(1, TaskStatus::Running, Some("schedule"), Some("Revisor: execução agendada"), 30),
        task(2, TaskStatus::Completed, Some("manual"), None, 120),
    ];
    let text = bot_runs_text(&list, now(), false);
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines[0], "ID        STATUS     ORIGEM  QUANDO     CUSTO  TÍTULO");
    assert_eq!(lines[1], "00000001  rodando    agenda  há 30 min      -  Revisor: execução agendada");
    assert_eq!(lines[2], "00000002  concluída  pedido  há 2 h         -  revise o PR");
    assert!(bot_runs_text(&[], now(), false).contains("av bot run"));
    let opened = run_opened(&list[0], false);
    assert_eq!(opened, "● 00000001  Revisor: execução agendada  (rodando)");
}

#[test]
fn recorrencia_em_frase() {
    let daily = |days: Vec<u8>| Recurrence::Daily { time: "09:00".into(), weekdays: days };
    assert_eq!(recurrence_text(&daily(vec![])), "todo dia às 09:00");
    assert_eq!(recurrence_text(&daily(vec![5, 4, 3, 2, 1])), "dias úteis às 09:00");
    assert_eq!(recurrence_text(&daily(vec![6, 7])), "fins de semana às 09:00");
    assert_eq!(recurrence_text(&daily(vec![1, 3, 5])), "seg, qua, sex às 09:00");
    assert_eq!(recurrence_text(&Recurrence::Interval { minutes: 30 }), "a cada 30 min");
    assert_eq!(recurrence_text(&Recurrence::Interval { minutes: 120 }), "a cada 2 h");
    assert_eq!(recurrence_text(&Recurrence::Interval { minutes: 2 * 24 * 60 }), "a cada 2 d");
    assert_eq!(recurrence_text(&Recurrence::Monthly { day: 5, time: "18:30".into() }), "todo dia 5 às 18:30");
    let at = now();
    let expected = format!("uma vez, {}", at.with_timezone(&Local).format("%d/%m/%Y %H:%M"));
    assert_eq!(recurrence_text(&Recurrence::Once { at }), expected);
}

#[test]
fn agendamentos_mostram_alvo_proxima_e_erro() {
    let bots = [bot(0xab, "Revisor", false)];
    let projects = [av_core::Project {
        id: Uuid::from_u128(7),
        name: "mono".into(),
        path: "/w/mono".into(),
        created_at: now(),
        instructions: String::new(),
        defaults: Default::default(),
        paused: false,
        connections: Vec::new(),
        skills: Vec::new(),
        check: None, check_command: None,
        origin: None,
    }];
    let mut report = schedule(
        1,
        "Relatório",
        true,
        Recurrence::Daily { time: "09:00".into(), weekdays: vec![1, 2, 3, 4, 5] },
        ScheduleTarget::Bot { bot_id: bots[0].id, prompt: String::new() },
    );
    report.last_run = Some(now() - Duration::hours(1));
    report.last_error = Some("pulado: a anterior ainda roda".into());
    let off = schedule(
        2,
        "Limpeza",
        false,
        Recurrence::Interval { minutes: 60 },
        ScheduleTarget::Task { project_id: Uuid::from_u128(7), preset_id: None, prompt: "limpe".into() },
    );
    let gone = schedule(
        3,
        "Órfão",
        true,
        Recurrence::Interval { minutes: 15 },
        ScheduleTarget::Task { project_id: Uuid::from_u128(9), preset_id: None, prompt: "x".into() },
    );
    let text = schedules_text(&[report.clone(), off.clone(), gone], &bots, &projects, now(), false);
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines[0], "NOME       ESTADO     QUANDO               PRÓXIMA  ALVO                 ÚLTIMA      ID");
    assert_eq!(lines[1], "Relatório  ligado     dias úteis às 09:00  em 3 h   bot Revisor          há 1 h (!)  00000001");
    assert_eq!(lines[2], "Limpeza    desligado  a cada 1 h           -        tarefa em mono       -           00000002");
    assert_eq!(lines[3], "Órfão      ligado     a cada 15 min        em 3 h   tarefa em (apagado)  -           00000003");
    assert_eq!(lines[4], "(!) Relatório: pulado: a anterior ainda roda");
    assert!(schedules_text(&[], &[], &[], now(), false).starts_with("nenhum agendamento"));
    assert_eq!(schedule_toggled(&report, now()), "Relatório ligado; a próxima execução é em 3 h");
    assert_eq!(schedule_toggled(&off, now()), "Limpeza desligado");
}
