//! Agendamentos no `Manager`: cadastro, disparo, `skip_if_running`, alvo apagado, "Rodar agora" e a subida.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;

use av_core::schedules::{Recurrence, Schedule, ScheduleInput, ScheduleTarget};
use av_core::{AgentKind, Autonomy, Manager, ManagerError, Project, Store, TaskStatus};
use chrono::Utc;
use uuid::Uuid;

const TARGET_DELETED: &str = "o alvo foi apagado: escolha outro bot ou projeto para religar";
const MISSED: &str = "perdido: a hora passou com o daemon desligado ou o computador suspenso";

fn fake_claude(body: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("av-test-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    av_fake_cli::sh(&dir.join("claude"), body)
}

fn manager_with(body: &str) -> Manager {
    Manager::with_binaries(Store::in_memory().unwrap(), HashMap::from([(AgentKind::ClaudeCode, fake_claude(body))])).unwrap()
}

fn manager() -> Manager {
    manager_with(r#"echo '{"type":"result","subtype":"success","result":"ok"}'"#)
}

/// Uma pasta nova e canônica no temporário, cadastrada como projeto.
fn project(mgr: &Manager) -> Project {
    let dir = std::env::temp_dir().join(format!("av-schedules-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let dir = av_core::paths::canonicalize(&dir).unwrap();
    mgr.add_project(dir.to_str().unwrap(), Some("Portal".into())).unwrap()
}

/// Um projeto num repositório com um commit (a execução do bot roda numa worktree).
fn repo_project(mgr: &Manager) -> Project {
    let portal = project(mgr);
    let repo = git2::Repository::init(&portal.path).unwrap();
    std::fs::write(std::path::Path::new(&portal.path).join("README.md"), "Portal\n").unwrap();
    let mut index = repo.index().unwrap();
    index.add_path(std::path::Path::new("README.md")).unwrap();
    let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
    let sig = git2::Signature::now("Teste", "teste@example.com").unwrap();
    repo.commit(Some("HEAD"), &sig, &sig, "primeiro", &tree, &[]).unwrap();
    portal
}

fn task_target(project: &Project) -> ScheduleTarget {
    ScheduleTarget::Task { project_id: project.id, preset_id: None, prompt: "  Resuma as mudanças de ontem.  ".into() }
}

fn input(name: &str, recurrence: Recurrence, target: ScheduleTarget) -> ScheduleInput {
    ScheduleInput { name: name.into(), enabled: None, recurrence, target, catch_up: None, skip_if_running: None }
}

fn hourly(mgr: &Manager, project: &Project) -> Schedule {
    mgr.save_schedule(None, input("Relatório", Recurrence::Interval { minutes: 60 }, task_target(project))).unwrap()
}

async fn wait_settled(mgr: &Manager, id: Uuid) {
    let mut rx = mgr.subscribe();
    tokio::time::timeout(Duration::from_secs(10), async {
        while !mgr.get_task(id).unwrap().status.is_settled() {
            let _ = rx.recv().await;
        }
    })
    .await
    .expect("tarefa não terminou a tempo");
}

#[test]
fn cria_com_os_padroes_e_calcula_a_proxima_execucao() {
    let mgr = manager();
    let portal = project(&mgr);
    let before = Utc::now();
    let schedule = hourly(&mgr, &portal);
    assert!(schedule.enabled && schedule.skip_if_running && !schedule.catch_up);
    let next = schedule.next_run.expect("ligado tem próxima");
    assert!(next >= before + chrono::Duration::minutes(60) && next <= Utc::now() + chrono::Duration::minutes(60));
    assert_eq!(schedule.target, ScheduleTarget::Task {
        project_id: portal.id,
        preset_id: None,
        prompt: "Resuma as mudanças de ontem.".into()
    });
    assert_eq!(mgr.schedules().unwrap(), std::slice::from_ref(&schedule));
    assert_eq!(mgr.schedule(schedule.id).unwrap(), schedule);

    // Desligado fica sem próxima; ligado de novo, ganha uma.
    let off = mgr.save_schedule(Some(schedule.id), ScheduleInput { enabled: Some(false), ..input("Relatório", Recurrence::Interval { minutes: 60 }, task_target(&portal)) }).unwrap();
    assert!(!off.enabled && off.next_run.is_none());
    let on = mgr.save_schedule(Some(schedule.id), ScheduleInput { enabled: Some(true), ..input("Relatório", Recurrence::Interval { minutes: 60 }, task_target(&portal)) }).unwrap();
    assert!(on.enabled && on.next_run.is_some());
    assert_eq!(on.created_at, schedule.created_at);

    mgr.delete_schedule(schedule.id).unwrap();
    assert!(matches!(mgr.schedule(schedule.id), Err(ManagerError::ScheduleNotFound(_))));
    assert!(matches!(mgr.delete_schedule(schedule.id), Err(ManagerError::ScheduleNotFound(_))));
}

#[test]
fn recusa_o_que_nao_vale() {
    let mgr = manager();
    let portal = project(&mgr);
    let every = |minutes| Recurrence::Interval { minutes };
    let invalid = |r: Result<Schedule, ManagerError>| assert!(matches!(r, Err(ManagerError::Invalid(_))), "{r:?}");
    invalid(mgr.save_schedule(None, input("  ", every(60), task_target(&portal))));
    invalid(mgr.save_schedule(None, input(&"x".repeat(61), every(60), task_target(&portal))));
    invalid(mgr.save_schedule(None, input("Curto demais", every(5), task_target(&portal))));
    invalid(mgr.save_schedule(None, input("Hora", Recurrence::Daily { time: "25:00".into(), weekdays: vec![] }, task_target(&portal))));
    invalid(mgr.save_schedule(None, input("Passado", Recurrence::Once { at: Utc::now() - chrono::Duration::hours(1) }, task_target(&portal))));
    let empty = ScheduleTarget::Task { project_id: portal.id, preset_id: None, prompt: "   ".into() };
    invalid(mgr.save_schedule(None, input("Vazio", every(60), empty)));

    let missing = ScheduleTarget::Task { project_id: Uuid::new_v4(), preset_id: None, prompt: "oi".into() };
    assert!(matches!(mgr.save_schedule(None, input("Sem projeto", every(60), missing)), Err(ManagerError::ProjectNotFound(_))));
    let no_preset = ScheduleTarget::Task { project_id: portal.id, preset_id: Some(Uuid::new_v4()), prompt: "oi".into() };
    assert!(matches!(mgr.save_schedule(None, input("Sem preset", every(60), no_preset)), Err(ManagerError::PresetNotFound(_))));
    let no_bot = ScheduleTarget::Bot { bot_id: Uuid::new_v4(), prompt: String::new() };
    assert!(matches!(mgr.save_schedule(None, input("Sem bot", every(60), no_bot)), Err(ManagerError::BotNotFound(_))));
    assert!(mgr.schedules().unwrap().is_empty());

    // O `once` desligado pode ficar no passado (o que já rodou continua editável).
    let off = ScheduleInput { enabled: Some(false), ..input("Rodou", Recurrence::Once { at: Utc::now() - chrono::Duration::hours(1) }, task_target(&portal)) };
    assert!(mgr.save_schedule(None, off).unwrap().next_run.is_none());
}

#[tokio::test]
async fn disparo_abre_a_tarefa_no_projeto_com_meta_e_avanca_pela_grade() {
    let mgr = manager();
    let portal = project(&mgr);
    mgr.update_project(portal.id, None, Some("Responda em português.".into()), None).unwrap();
    let schedule = hourly(&mgr, &portal);
    let due = schedule.next_run.unwrap();

    // Antes da hora não dispara.
    assert!(mgr.due_schedules(due - chrono::Duration::seconds(1)).unwrap().is_empty());
    assert!(mgr.fire_schedule(schedule.id, due - chrono::Duration::seconds(1)).unwrap().is_none());

    let now = due + chrono::Duration::seconds(12);
    assert_eq!(mgr.due_schedules(now).unwrap().len(), 1);
    let task = mgr.fire_schedule(schedule.id, now).unwrap().expect("abriu a tarefa").task().unwrap().clone();
    assert_eq!(task.spec.cwd, portal.path);
    assert_eq!(task.spec.prompt, "Resuma as mudanças de ontem.");
    assert_eq!(task.meta.get("schedule.id"), Some(&schedule.id.to_string()));
    assert_eq!(task.meta.get("schedule.name").map(String::as_str), Some("Relatório"));
    assert!(task.spec.instructions.as_deref().unwrap_or_default().contains("Responda em português."), "instruções do projeto");
    assert_eq!(task.spec.autonomy, Autonomy::Full);

    let saved = mgr.schedule(schedule.id).unwrap();
    assert_eq!(saved.last_task, Some(task.id));
    assert_eq!(saved.last_run, Some(now));
    assert_eq!(saved.last_error, None);
    // A próxima segue a grade da hora marcada, não a hora em que rodou.
    assert_eq!(saved.next_run, Some(due + chrono::Duration::minutes(60)));
    // Já disparado: a mesma volta não abre outra.
    assert!(mgr.fire_schedule(schedule.id, now).unwrap().is_none());
    // O estado da última tarefa vem da tarefa, na leitura: nasce na fila (ou rodando) e acompanha o fim.
    assert!(matches!(saved.last_status, Some(TaskStatus::Queued | TaskStatus::Running)), "{:?}", saved.last_status);
    wait_settled(&mgr, task.id).await;
    let finished = mgr.get_task(task.id).unwrap().status;
    assert_eq!(mgr.schedule(schedule.id).unwrap().last_status, Some(finished));
    assert_eq!(mgr.schedules().unwrap()[0].last_status, Some(finished));
    assert_eq!(mgr.schedule_runs(schedule.id, 10).unwrap().iter().map(|t| t.id).collect::<Vec<_>>(), [task.id]);
    // Sem tarefa, sem estado; a tarefa apagada também.
    assert_eq!(hourly(&mgr, &portal).last_status, None);
    mgr.delete_task(task.id).unwrap();
    assert_eq!(mgr.schedule(schedule.id).unwrap().last_status, None);
}

#[tokio::test]
async fn com_a_anterior_rodando_pula_e_avisa_sem_skip_abre_outra() {
    let mgr = manager_with(r#"sleep 2; echo '{"type":"result","subtype":"success","result":"ok"}'"#);
    let portal = project(&mgr);
    let schedule = mgr.save_schedule(None, input("Varredura", Recurrence::Interval { minutes: 15 }, task_target(&portal))).unwrap();
    let first_due = schedule.next_run.unwrap();
    let first = mgr.fire_schedule(schedule.id, first_due).unwrap().unwrap().task().unwrap().clone();

    let second_due = mgr.schedule(schedule.id).unwrap().next_run.unwrap();
    assert!(mgr.fire_schedule(schedule.id, second_due).unwrap().is_none(), "a anterior ainda roda");
    let skipped = mgr.schedule(schedule.id).unwrap();
    assert_eq!(skipped.last_error.as_deref(), Some("pulado: a anterior ainda roda"));
    assert_eq!(skipped.last_task, Some(first.id));
    assert_eq!(skipped.next_run, Some(second_due + chrono::Duration::minutes(15)));

    let free = ScheduleInput { skip_if_running: Some(false), ..input("Varredura", Recurrence::Interval { minutes: 15 }, task_target(&portal)) };
    let edited = mgr.save_schedule(Some(schedule.id), free).unwrap();
    assert_eq!(edited.last_run, Some(first_due), "editar não apaga o resultado da última vez");
    let second = mgr.fire_schedule(schedule.id, edited.next_run.unwrap()).unwrap().expect("sem skip abre outra").task().unwrap().clone();
    assert_ne!(second.id, first.id);
    wait_settled(&mgr, first.id).await;
    wait_settled(&mgr, second.id).await;
    assert_eq!(mgr.schedule_runs(schedule.id, 10).unwrap().len(), 2);
}

#[tokio::test]
async fn uma_vez_se_desliga_depois_de_rodar() {
    let mgr = manager();
    let portal = project(&mgr);
    let at = Utc::now() + chrono::Duration::hours(2);
    let schedule = mgr.save_schedule(None, input("Uma vez", Recurrence::Once { at }, task_target(&portal))).unwrap();
    assert_eq!(schedule.next_run, Some(at));
    let task = mgr.fire_schedule(schedule.id, at).unwrap().unwrap().task().unwrap().clone();
    let saved = mgr.schedule(schedule.id).unwrap();
    assert!(!saved.enabled && saved.next_run.is_none());
    assert!(mgr.due_schedules(at + chrono::Duration::days(1)).unwrap().is_empty());
    wait_settled(&mgr, task.id).await;
}

#[tokio::test]
async fn projeto_apagado_desliga_na_hora_e_ainda_da_para_desligar_editar_e_apagar() {
    let mgr = manager();
    let portal = project(&mgr);
    let schedule = hourly(&mgr, &portal);
    mgr.remove_project(portal.id).unwrap();
    // Desligado na hora, com o motivo; nunca apagado sozinho.
    let saved = mgr.schedule(schedule.id).unwrap();
    assert!(!saved.enabled && saved.next_run.is_none());
    assert_eq!(saved.last_error.as_deref(), Some(TARGET_DELETED));
    assert_eq!(mgr.schedules().unwrap().len(), 1);
    assert!(mgr.fire_schedule(schedule.id, schedule.next_run.unwrap()).unwrap().is_none());

    // Desligar (como o `av schedule off`, que manda o alvo de volta) funciona.
    let off = ScheduleInput { enabled: Some(false), ..input("Relatório", Recurrence::Interval { minutes: 60 }, task_target(&portal)) };
    assert!(!mgr.save_schedule(Some(schedule.id), off).unwrap().enabled);
    // Ligar ou editar mantendo o alvo apagado é recusado com o que fazer.
    let on = ScheduleInput { enabled: Some(true), ..input("Relatório", Recurrence::Interval { minutes: 60 }, task_target(&portal)) };
    match mgr.save_schedule(Some(schedule.id), on) {
        Err(ManagerError::Invalid(message)) => {
            assert_eq!(message, "o projeto deste agendamento foi apagado; escolha outro alvo ou desligue");
        }
        other => panic!("esperava a recusa: {other:?}"),
    }
    // Um alvo novo que não existe continua sendo o 404 de sempre.
    let other = ScheduleTarget::Task { project_id: Uuid::new_v4(), preset_id: None, prompt: "oi".into() };
    let on_other = ScheduleInput { enabled: Some(true), ..input("Relatório", Recurrence::Interval { minutes: 60 }, other) };
    assert!(matches!(mgr.save_schedule(Some(schedule.id), on_other), Err(ManagerError::ProjectNotFound(_))));
    // Trocar para um projeto que existe religa.
    let docs = project(&mgr);
    let moved = ScheduleInput { enabled: Some(true), ..input("Relatório", Recurrence::Interval { minutes: 60 }, task_target(&docs)) };
    let moved = mgr.save_schedule(Some(schedule.id), moved).unwrap();
    assert!(moved.enabled && moved.next_run.is_some() && moved.last_error.is_none());
    mgr.delete_schedule(schedule.id).unwrap();
}

#[tokio::test]
async fn preset_apagado_vira_sem_preset_e_o_agendamento_segue_ligado() {
    let mgr = manager();
    let portal = project(&mgr);
    let preset: av_core::PresetInput =
        serde_json::from_value(serde_json::json!({ "name": "Relator", "agent": "claude_code" })).unwrap();
    let preset = mgr.create_preset(preset).unwrap();
    let target = ScheduleTarget::Task { project_id: portal.id, preset_id: Some(preset.id), prompt: "Resuma.".into() };
    let schedule = mgr.save_schedule(None, input("Com preset", Recurrence::Interval { minutes: 60 }, target)).unwrap();
    mgr.delete_preset(preset.id).unwrap();
    let saved = mgr.schedule(schedule.id).unwrap();
    assert_eq!(saved.target, ScheduleTarget::Task { project_id: portal.id, preset_id: None, prompt: "Resuma.".into() });
    assert!(saved.enabled && saved.next_run == schedule.next_run && saved.last_error.is_none());
    let task = mgr.fire_schedule(schedule.id, schedule.next_run.unwrap()).unwrap().expect("roda sem preset").task().unwrap().clone();
    assert_eq!(task.spec.preset_id, None);
    wait_settled(&mgr, task.id).await;
}

#[tokio::test]
async fn rodar_agora_vale_desligado_e_nao_mexe_na_proxima_data() {
    let mgr = manager();
    let portal = project(&mgr);
    let off = ScheduleInput { enabled: Some(false), ..input("Manual", Recurrence::Interval { minutes: 60 }, task_target(&portal)) };
    let schedule = mgr.save_schedule(None, off).unwrap();
    let task = mgr.run_schedule_now(schedule.id).unwrap().task().unwrap().clone();
    assert_eq!(task.meta.get("schedule.id"), Some(&schedule.id.to_string()));
    let saved = mgr.schedule(schedule.id).unwrap();
    assert_eq!(saved.last_task, Some(task.id));
    assert!(!saved.enabled && saved.next_run.is_none());
    wait_settled(&mgr, task.id).await;
    assert!(matches!(mgr.run_schedule_now(Uuid::new_v4()), Err(ManagerError::ScheduleNotFound(_))));
}

#[test]
fn na_subida_so_recupera_quem_tem_catch_up() {
    let mgr = manager();
    let portal = project(&mgr);
    let plain = hourly(&mgr, &portal);
    let catch_up = ScheduleInput { catch_up: Some(true), ..input("Recupera", Recurrence::Interval { minutes: 60 }, task_target(&portal)) };
    let catch_up = mgr.save_schedule(None, catch_up).unwrap();
    let at = Utc::now() + chrono::Duration::minutes(30);
    let once = mgr.save_schedule(None, input("Uma vez", Recurrence::Once { at }, task_target(&portal))).unwrap();

    // O daemon volta 3 h e 10 min depois da hora marcada do primeiro.
    let due = plain.next_run.unwrap();
    let now = due + chrono::Duration::minutes(190);
    assert_eq!(mgr.resume_schedules(now).unwrap(), 2);
    // Sem `catch_up`: só a próxima da grade depois de agora.
    assert_eq!(mgr.schedule(plain.id).unwrap().next_run, Some(due + chrono::Duration::minutes(240)));
    assert_eq!(mgr.schedule(plain.id).unwrap().last_error.as_deref(), Some(MISSED));
    // Com `catch_up`: continua vencido, para rodar uma vez na primeira volta.
    assert_eq!(mgr.schedule(catch_up.id).unwrap().next_run, catch_up.next_run);
    assert_eq!(mgr.due_schedules(now).unwrap().iter().map(|s| s.id).collect::<Vec<_>>(), [catch_up.id]);
    // O `once` perdido se desliga com o aviso.
    let once = mgr.schedule(once.id).unwrap();
    assert!(!once.enabled && once.next_run.is_none());
    assert_eq!(once.last_error.as_deref(), Some(MISSED));

    // Reiniciar bem na hora (dentro da folga) ainda roda.
    let fresh = mgr.schedule(plain.id).unwrap().next_run.unwrap();
    assert_eq!(mgr.resume_schedules(fresh + chrono::Duration::seconds(30)).unwrap(), 0);
}

#[tokio::test]
async fn alvo_bot_abre_a_execucao_do_bot_e_o_bot_pausado_recusa() {
    let mgr = manager();
    let portal = repo_project(&mgr);
    let bot_input = |paused: bool| -> av_core::bots::BotInput {
        serde_json::from_value(serde_json::json!({
            "name": "Relator", "kind": "general", "instructions": "Resuma o que mudou no portal.",
            "home_project": portal.id, "paused": paused,
        }))
        .unwrap()
    };
    let bot = mgr.save_bot(None, bot_input(false)).unwrap();
    let target = ScheduleTarget::Bot { bot_id: bot.id, prompt: String::new() };
    let schedule = mgr.save_schedule(None, input("Resumo do bot", Recurrence::Interval { minutes: 60 }, target)).unwrap();

    let due = schedule.next_run.unwrap();
    let task = mgr.fire_schedule(schedule.id, due).unwrap().and_then(|o| o.task().cloned());
    let task = task.unwrap_or_else(|| panic!("não abriu: {:?}", mgr.schedule(schedule.id).unwrap().last_error));
    assert_eq!(task.spec.cwd, portal.path);
    assert_eq!(task.meta.get("bot.id"), Some(&bot.id.to_string()));
    assert_eq!(task.meta.get("bot.source").map(String::as_str), Some("schedule"));
    assert_eq!(task.meta.get("schedule.id"), Some(&schedule.id.to_string()));
    assert_eq!(mgr.schedule(schedule.id).unwrap().last_task, Some(task.id));
    wait_settled(&mgr, task.id).await;

    // Bot pausado: a vez fica com o erro, e o agendamento continua ligado.
    mgr.save_bot(Some(bot.id), bot_input(true)).unwrap();
    let due = mgr.schedule(schedule.id).unwrap().next_run.unwrap();
    assert!(mgr.fire_schedule(schedule.id, due).unwrap().is_none());
    let paused = mgr.schedule(schedule.id).unwrap();
    assert!(paused.enabled && paused.next_run.is_some());
    assert!(paused.last_error.as_deref().unwrap_or_default().contains("pausado"), "{:?}", paused.last_error);

    // Bot apagado: desliga na hora, com o motivo.
    mgr.delete_bot(bot.id).unwrap();
    let gone = mgr.schedule(schedule.id).unwrap();
    assert!(!gone.enabled && gone.next_run.is_none());
    assert_eq!(gone.last_error.as_deref(), Some(TARGET_DELETED));
    assert!(mgr.fire_schedule(schedule.id, paused.next_run.unwrap()).unwrap().is_none());
    // Desligar e apagar continuam funcionando; religar com o bot apagado é recusado com o motivo.
    let bot_target = || ScheduleTarget::Bot { bot_id: bot.id, prompt: String::new() };
    let off = ScheduleInput { enabled: Some(false), ..input("Resumo do bot", Recurrence::Interval { minutes: 60 }, bot_target()) };
    mgr.save_schedule(Some(schedule.id), off).unwrap();
    let on = ScheduleInput { enabled: Some(true), ..input("Resumo do bot", Recurrence::Interval { minutes: 60 }, bot_target()) };
    let refused = mgr.save_schedule(Some(schedule.id), on).unwrap_err();
    assert_eq!(refused.to_string(), "o bot deste agendamento foi apagado; escolha outro alvo ou desligue");
    mgr.delete_schedule(schedule.id).unwrap();
}

#[tokio::test]
async fn relogio_atrasado_depois_de_suspender_so_recupera_com_catch_up() {
    let mgr = manager();
    let portal = project(&mgr);
    let plain = hourly(&mgr, &portal);
    let due = plain.next_run.unwrap();
    // O computador dormiu 3 h com o daemon de pé: a vez marcada não roda, só ganha a próxima da grade.
    let now = due + chrono::Duration::minutes(180);
    assert!(mgr.fire_schedule(plain.id, now).unwrap().is_none());
    let saved = mgr.schedule(plain.id).unwrap();
    assert_eq!(saved.next_run, Some(due + chrono::Duration::minutes(240)));
    assert_eq!(saved.last_error.as_deref(), Some(MISSED));
    assert_eq!((saved.last_run, saved.last_task), (None, None));
    // Dentro da folga ainda roda.
    let late = saved.next_run.unwrap() + chrono::Duration::seconds(90);
    let task = mgr.fire_schedule(plain.id, late).unwrap().expect("atraso pequeno ainda roda").task().unwrap().clone();
    wait_settled(&mgr, task.id).await;

    // Com `catch_up`, a vez atrasada roda uma vez.
    let catch_up = ScheduleInput { catch_up: Some(true), ..input("Recupera", Recurrence::Interval { minutes: 60 }, task_target(&portal)) };
    let catch_up = mgr.save_schedule(None, catch_up).unwrap();
    let now = catch_up.next_run.unwrap() + chrono::Duration::minutes(180);
    let task = mgr.fire_schedule(catch_up.id, now).unwrap().expect("recupera a vez atrasada").task().unwrap().clone();
    assert!(mgr.fire_schedule(catch_up.id, now).unwrap().is_none(), "só uma vez");
    wait_settled(&mgr, task.id).await;
}

#[tokio::test]
async fn renomear_o_once_que_ja_rodou_nao_o_religa() {
    let mgr = manager();
    let portal = project(&mgr);
    let at = Utc::now() + chrono::Duration::hours(1);
    let once = mgr.save_schedule(None, input("Uma vez", Recurrence::Once { at }, task_target(&portal))).unwrap();
    let task = mgr.fire_schedule(once.id, at).unwrap().unwrap().task().unwrap().clone();
    // O usuário renomeia sem mandar `enabled`: vale o estado de agora (desligado), sem erro de data no passado.
    let renamed = mgr.save_schedule(Some(once.id), input("Renomeado", Recurrence::Once { at }, task_target(&portal))).unwrap();
    assert_eq!(renamed.name, "Renomeado");
    assert!(!renamed.enabled && renamed.next_run.is_none());
    wait_settled(&mgr, task.id).await;
}

/// Disparo e edição ao mesmo tempo, em threads de bloqueio, muitas vezes: qualquer que seja a ordem, a edição do
/// usuário vale por inteiro (a trava do agendamento põe uma depois da outra).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn disparo_e_edicao_ao_mesmo_tempo_nao_desfazem_a_edicao() {
    let mgr = manager();
    let portal = project(&mgr);
    let tomorrow = Utc::now() + chrono::Duration::days(1);
    let mut tasks = Vec::new();
    for round in 0..15 {
        // A: a recorrência vira `once` amanhã no meio do disparo do intervalo.
        let a = hourly(&mgr, &portal);
        // B: o usuário desliga no meio do disparo.
        let b = hourly(&mgr, &portal);
        // C: um `once` dispara (e se desliga) enquanto o usuário o renomeia sem mandar `enabled`.
        let at = Utc::now() + chrono::Duration::hours(1);
        let c = mgr.save_schedule(None, input("Uma vez", Recurrence::Once { at }, task_target(&portal))).unwrap();
        let mut handles = Vec::new();
        for (schedule, due) in [(a.id, a.next_run.unwrap()), (b.id, b.next_run.unwrap()), (c.id, at)] {
            let m = mgr.clone();
            handles.push(tokio::task::spawn_blocking(move || m.fire_schedule(schedule, due).unwrap()));
        }
        let edits = [
            (a.id, input("Relatório", Recurrence::Once { at: tomorrow }, task_target(&portal))),
            (b.id, ScheduleInput { enabled: Some(false), ..input("Relatório", Recurrence::Interval { minutes: 60 }, task_target(&portal)) }),
            (c.id, input(&format!("Renomeado {round}"), Recurrence::Once { at }, task_target(&portal))),
        ];
        for (schedule, edit) in edits {
            let m = mgr.clone();
            handles.push(tokio::task::spawn_blocking(move || {
                m.save_schedule(Some(schedule), edit).unwrap();
                None
            }));
        }
        for handle in handles {
            tasks.extend(handle.await.unwrap().map(|t| t.id()));
        }
        let a = mgr.schedule(a.id).unwrap();
        assert!(a.enabled && a.next_run == Some(tomorrow), "rodada {round}: o once novo continua marcado: {a:?}");
        let b = mgr.schedule(b.id).unwrap();
        assert!(!b.enabled && b.next_run.is_none(), "rodada {round}: desligado fica sem próxima data: {b:?}");
        let c = mgr.schedule(c.id).unwrap();
        assert!(!c.enabled && c.next_run.is_none(), "rodada {round}: o once que rodou não volta a ligar: {c:?}");
        assert_eq!(c.name, format!("Renomeado {round}"));
    }
    for task in tasks {
        wait_settled(&mgr, task).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn rodar_agora_que_termina_antes_nao_libera_a_vez_da_marcada_que_ainda_roda() {
    let mgr = manager_with(r#"if [ -f segura ]; then rm segura; while [ ! -f go ]; do sleep 0.02; done; fi; echo '{"type":"result","subtype":"success","result":"ok"}'"#);
    let portal = project(&mgr);
    let file = |name: &str| std::path::Path::new(&portal.path).join(name);
    let schedule = hourly(&mgr, &portal);
    std::fs::write(file("segura"), "").unwrap();
    let marked = mgr.fire_schedule(schedule.id, schedule.next_run.unwrap()).unwrap().unwrap().task().unwrap().clone();
    tokio::time::timeout(Duration::from_secs(5), async {
        while file("segura").exists() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    let now = mgr.run_schedule_now(schedule.id).unwrap().task().unwrap().clone();
    wait_settled(&mgr, now.id).await;
    let due = mgr.schedule(schedule.id).unwrap().next_run.unwrap();
    assert!(mgr.fire_schedule(schedule.id, due).unwrap().is_none(), "abriu outra com a anterior ainda rodando");
    std::fs::write(file("go"), "").unwrap();
    wait_settled(&mgr, marked.id).await;
    let due = mgr.schedule(schedule.id).unwrap().next_run.unwrap();
    let next = mgr.fire_schedule(schedule.id, due).unwrap().expect("com todas acabadas, abre").task().unwrap().clone();
    wait_settled(&mgr, next.id).await;
}

/// O preset que pede worktree ("quando a pasta for um repositório git") roda na própria pasta fora de um.
#[tokio::test]
async fn preset_com_worktree_roda_na_pasta_que_nao_e_repositorio() {
    let mgr = manager();
    let portal = project(&mgr);
    let preset: av_core::PresetInput =
        serde_json::from_value(serde_json::json!({ "name": "Escritor", "agent": "claude_code", "isolated": true })).unwrap();
    let preset = mgr.create_preset(preset).unwrap();
    let target = ScheduleTarget::Task { project_id: portal.id, preset_id: Some(preset.id), prompt: "Resuma.".into() };
    let schedule = mgr.save_schedule(None, input("Notas", Recurrence::Interval { minutes: 60 }, target)).unwrap();
    let fired = mgr.fire_schedule(schedule.id, schedule.next_run.unwrap()).unwrap();
    assert_eq!(mgr.schedule(schedule.id).unwrap().last_error, None);
    let task = fired.expect("abre a tarefa").task().unwrap().clone();
    assert!(!task.spec.isolated);
    wait_settled(&mgr, task.id).await;
}
