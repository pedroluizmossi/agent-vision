//! Trabalho contínuo por projeto (ADR 0045), com uma CLI falsa: o que dispara, o que nunca dispara e a
//! garantia de um objetivo por demanda.
use std::collections::HashMap;
use std::path::PathBuf;

use av_core::continuous::{ContinuousMode, ContinuousOutcome, ContinuousPolicy, ContinuousReason};
use av_core::work::{WorkFields, WorkKind};
use av_core::{AgentKind, Limits, Manager, Store, TaskFilter};
use chrono::{NaiveDate, NaiveDateTime};
use uuid::Uuid;

fn folder() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("av-continuous-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    av_core::paths::canonicalize(&dir).unwrap()
}

fn manager(store: Store) -> Manager {
    let claude = av_fake_cli::sh(
        &folder().join("claude"),
        r#"echo '{"type":"system","subtype":"init","session_id":"sessao","model":"fake"}'
echo '{"type":"result","subtype":"success","result":"Certo."}'"#,
    );
    Manager::with_limits(store, HashMap::from([(AgentKind::ClaudeCode, claude)]), Limits::default()).unwrap()
}

/// Uma segunda-feira às 10h.
fn monday() -> NaiveDateTime {
    NaiveDate::from_ymd_opt(2026, 12, 14).unwrap().and_hms_opt(10, 0, 0).unwrap()
}

fn policy(mode: ContinuousMode) -> ContinuousPolicy {
    ContinuousPolicy { mode, quiet_secs: 0, per_hour: 2, ..Default::default() }
}

fn task(mgr: &Manager, project: Uuid, title: &str) -> Uuid {
    mgr.create_work_item(project, WorkKind::Task, WorkFields { title: title.into(), ..Default::default() }).unwrap().id
}

fn continuous(mgr: &Manager, project: Uuid) -> usize {
    let meta = [("continuous.project".to_owned(), project.to_string())];
    mgr.list_tasks_with_meta(50, None, &TaskFilter::default(), &meta, None).unwrap().len()
}

#[tokio::test(flavor = "multi_thread")]
async fn desligar_vale_com_o_preset_da_politica_ja_apagado() {
    let mgr = manager(Store::in_memory().unwrap());
    let project = mgr.add_project(folder().to_str().unwrap(), None).unwrap().id;
    let preset = mgr.create_preset(serde_json::from_value(serde_json::json!({ "name": "Meu", "agent": "claude_code" })).unwrap()).unwrap().id;
    let with_preset = |mode| ContinuousPolicy { preset_id: Some(preset), ..policy(mode) };
    mgr.set_continuous_policy(project, with_preset(ContinuousMode::Active), monday()).unwrap();
    mgr.delete_preset(preset).unwrap();
    // Ligado, o preset precisa existir.
    let err = mgr.set_continuous_policy(project, with_preset(ContinuousMode::Simulate), monday()).unwrap_err();
    assert!(matches!(err, av_core::ManagerError::PresetNotFound(_)), "{err}");
    mgr.set_continuous_policy(project, with_preset(ContinuousMode::Off), monday()).unwrap();
    assert_eq!(mgr.continuous_policy(project).unwrap().mode, ContinuousMode::Off);
}

#[tokio::test(flavor = "multi_thread")]
async fn religar_depois_da_simulacao_nao_dispara_o_que_ja_tinha_sido_visto() {
    let mgr = manager(Store::in_memory().unwrap());
    let project = mgr.add_project(folder().to_str().unwrap(), None).unwrap().id;
    mgr.set_continuous_policy(project, policy(ContinuousMode::Simulate), monday()).unwrap();
    // Nasce durante a simulação: a volta do relógio a registra como vista.
    let seen = task(&mgr, project, "Vista na simulação");
    assert!(mgr.continuous_run(project, monday()).unwrap().is_empty());
    mgr.set_continuous_policy(project, policy(ContinuousMode::Off), monday()).unwrap();
    let state = mgr.set_continuous_policy(project, policy(ContinuousMode::Active), monday()).unwrap();
    assert_eq!(state.decisions.iter().find(|d| d.item == seen).unwrap().reason, ContinuousReason::Baseline);
    assert!(mgr.continuous_run(project, monday()).unwrap().is_empty(), "ligar de novo não dispara o que já existia");
    assert_eq!(continuous(&mgr, project), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn evento_repetido_e_relogio_juntos_abrem_um_objetivo_e_o_passado_nao_dispara() {
    let mgr = manager(Store::in_memory().unwrap());
    let project = mgr.add_project(folder().to_str().unwrap(), None).unwrap().id;
    let old = task(&mgr, project, "Antiga");
    let state = mgr.set_continuous_policy(project, policy(ContinuousMode::Active), monday()).unwrap();
    assert!(state.policy.since.is_some());
    assert_eq!(state.decisions.iter().find(|d| d.item == old).unwrap().reason, ContinuousReason::Baseline);
    assert!(mgr.continuous_run(project, monday()).unwrap().is_empty(), "o que já existia não dispara");

    let new = task(&mgr, project, "Nova");
    // O mesmo evento duas vezes e várias voltas do relógio ao mesmo tempo.
    mgr.update_work_item(project, new, WorkFields { title: "Nova".into(), ..Default::default() }).unwrap();
    let runs: Vec<_> = (0..4).map(|_| {
        let mgr = mgr.clone();
        tokio::task::spawn_blocking(move || mgr.continuous_run(project, monday()).unwrap().len())
    }).collect();
    let mut opened = 0;
    for run in runs { opened += run.await.unwrap(); }
    assert_eq!(opened, 1, "uma demanda, um objetivo");
    assert_eq!(continuous(&mgr, project), 1);
    let item = mgr.work_item(project, new).unwrap();
    let execution = item.execution_id.expect("a execução responde pelo item");
    let run = mgr.get_task(execution).unwrap();
    assert_eq!(run.meta.get("continuous.project"), Some(&project.to_string()));
    assert!(run.spec.autonomy <= av_core::Autonomy::Full);
    let state = mgr.continuous_state(project, monday()).unwrap();
    assert_eq!((state.runs.len(), state.runs[0].outcome, state.runs[0].task), (1, ContinuousOutcome::Started, Some(execution)));
    assert!(mgr.continuous_run(project, monday()).unwrap().is_empty(), "a versão que já abriu não abre de novo");

    // Editar o pedido é uma demanda nova, mas o item já tem responsável.
    mgr.continuous_tick(monday());
    assert_eq!(continuous(&mgr, project), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn simulacao_mostra_sem_iniciar_e_teto_janela_pausa_e_desligar_seguram() {
    let mgr = manager(Store::in_memory().unwrap());
    let project = mgr.add_project(folder().to_str().unwrap(), None).unwrap().id;
    mgr.set_continuous_policy(project, policy(ContinuousMode::Simulate), monday()).unwrap();
    let ids = [task(&mgr, project, "A"), task(&mgr, project, "B"), task(&mgr, project, "C")];
    let feature = mgr.create_work_item(project, WorkKind::Feature, WorkFields { title: "F".into(), ..Default::default() }).unwrap().id;
    assert_eq!(mgr.continuous_tick(monday()), 0, "simulação não inicia");
    let reason = |id: Uuid, at| mgr.continuous_state(project, at).unwrap().decisions.into_iter().find(|d| d.item == id).unwrap().reason;
    assert_eq!(reason(ids[0], monday()), ContinuousReason::Ready);
    assert_eq!(reason(ids[2], monday()), ContinuousReason::Cap, "o teto por hora vale já na simulação");
    assert_eq!(reason(feature, monday()), ContinuousReason::Kind);
    assert_eq!(continuous(&mgr, project), 0);

    // Fora da janela e com o projeto pausado, nada inicia mesmo ativo.
    let night = ContinuousPolicy { from_hour: 22, to_hour: 6, ..policy(ContinuousMode::Active) };
    mgr.set_continuous_policy(project, night, monday()).unwrap();
    assert_eq!(reason(ids[0], monday()), ContinuousReason::Window);
    assert_eq!(mgr.continuous_tick(monday()), 0);
    mgr.set_continuous_policy(project, policy(ContinuousMode::Active), monday()).unwrap();
    mgr.set_project_paused(project, true).unwrap();
    assert_eq!(reason(ids[0], monday()), ContinuousReason::Paused);
    assert_eq!(mgr.continuous_tick(monday()), 0);
    mgr.set_project_paused(project, false).unwrap();

    // Ativa: o que a simulação mostrou inicia, até o teto.
    assert_eq!(mgr.continuous_tick(monday()), 2);
    assert_eq!(reason(ids[2], monday()), ContinuousReason::Cap);
    // Desligar impede novas execuções.
    mgr.set_continuous_policy(project, policy(ContinuousMode::Off), monday()).unwrap();
    task(&mgr, project, "D");
    assert_eq!(mgr.continuous_tick(monday()), 0);
    assert_eq!(continuous(&mgr, project), 2);

    // Limites: fonte não autorizada e preset que não existe.
    let none = ContinuousPolicy { sources: Vec::new(), ..policy(ContinuousMode::Simulate) };
    mgr.set_continuous_policy(project, none, monday()).unwrap();
    let late = task(&mgr, project, "E");
    assert_eq!(reason(late, monday()), ContinuousReason::Source);
    let ghost = ContinuousPolicy { preset_id: Some(Uuid::new_v4()), ..policy(ContinuousMode::Simulate) };
    assert!(mgr.set_continuous_policy(project, ghost, monday()).is_err());
    assert!(mgr.set_continuous_policy(project, ContinuousPolicy { per_hour: 0, ..policy(ContinuousMode::Simulate) }, monday()).is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn reiniciar_o_daemon_nao_dispara_o_backlog_antigo() {
    let db = folder().join("av.db");
    let dir = folder();
    let (project, started) = {
        let mgr = manager(Store::open(&db).unwrap());
        let project = mgr.add_project(dir.to_str().unwrap(), None).unwrap().id;
        task(&mgr, project, "Antiga");
        mgr.set_continuous_policy(project, policy(ContinuousMode::Active), monday()).unwrap();
        let new = task(&mgr, project, "Nova");
        assert_eq!(mgr.continuous_tick(monday()), 1);
        let execution = mgr.work_item(project, new).unwrap().execution_id.unwrap();
        // Espera a execução assentar para o banco fechar limpo.
        let mut rx = mgr.subscribe();
        while !mgr.get_task(execution).unwrap().status.is_settled() { let _ = rx.recv().await; }
        mgr.shutdown().await;
        (project, execution)
    };
    // As tarefas de fundo do primeiro daemon soltam o banco logo depois do encerramento.
    let mut store = Store::open(&db);
    for _ in 0..100 {
        if store.is_ok() { break; }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        store = Store::open(&db);
    }
    let mgr = manager(store.unwrap());
    assert_eq!(mgr.continuous_tick(monday()), 0, "depois de reiniciar, nem o antigo nem o que já abriu disparam");
    assert_eq!(continuous(&mgr, project), 1);
    assert_eq!(mgr.continuous_state(project, monday()).unwrap().runs[0].task, Some(started));
}

/// Uma issue do GitHub no repositório `repo`.
fn issue(repo: &str, id: &str) -> av_core::integrations::WorkItem {
    serde_json::from_value(serde_json::json!({
        "provider": "github", "id": id, "title": format!("Item {id}"), "kind": null, "state": "open",
        "url": format!("https://github.com/{repo}/issues/{id}"), "labels": [], "assignees": [], "updated_at": null, "body": null, "created_at": null,
    }))
    .unwrap()
}

/// O vínculo muda de onde a demanda vem, e não a demanda: o que já existia continua sem disparar.
#[tokio::test(flavor = "multi_thread")]
async fn vincular_ou_desvincular_um_item_antigo_nao_abre_execucao() {
    let mgr = manager(Store::in_memory().unwrap());
    let project = mgr.add_project(folder().to_str().unwrap(), None).unwrap().id;
    let link: av_core::work::ExternalWork = serde_json::from_value(serde_json::json!({
        "provider": "github", "item": "7", "url": "https://github.com/acme/api/issues/7", "remote_state": null, "synced_at": null,
        "error": null, "local_status": "open",
    }))
    .unwrap();
    let local = task(&mgr, project, "Antiga");
    let brought = mgr.import_work_item(project, WorkKind::Task, None, &issue("acme/api", "8"), None).unwrap().id;
    let both = ContinuousPolicy { sources: vec!["local".into(), "github".into()], ..policy(ContinuousMode::Active) };
    mgr.set_continuous_policy(project, both, monday()).unwrap();
    mgr.set_work_external(project, local, Some(link)).unwrap();
    mgr.set_work_external(project, brought, None).unwrap();
    assert_eq!(mgr.continuous_run(project, monday()).unwrap().len(), 0);
    // Editar depois é uma demanda nova, e dispara uma vez só, com ou sem o vínculo.
    mgr.update_work_item(project, local, WorkFields { title: "Outra".into(), ..Default::default() }).unwrap();
    assert_eq!(mgr.continuous_run(project, monday()).unwrap().len(), 1);
    assert_eq!(mgr.continuous_state(project, monday()).unwrap().runs.len(), 1);
    mgr.set_work_external(project, local, None).unwrap();
    assert_eq!(mgr.continuous_state(project, monday()).unwrap().runs.len(), 1, "a mesma execução não conta duas vezes");
}

/// Voltar ao texto anterior também é mexer no item: ele espera assentar de novo.
#[tokio::test(flavor = "multi_thread")]
async fn voltar_ao_texto_anterior_espera_assentar_de_novo() {
    let mgr = manager(Store::in_memory().unwrap());
    let project = mgr.add_project(folder().to_str().unwrap(), None).unwrap().id;
    mgr.set_continuous_policy(project, ContinuousPolicy { quiet_secs: 1, ..policy(ContinuousMode::Active) }, monday()).unwrap();
    let id = task(&mgr, project, "A");
    let edit = |title: &str| mgr.update_work_item(project, id, WorkFields { title: title.into(), ..Default::default() }).unwrap();
    edit("B");
    tokio::time::sleep(std::time::Duration::from_millis(1200)).await;
    edit("A");
    assert_eq!(mgr.continuous_run(project, monday()).unwrap().len(), 0, "acabou de ser editado");
    tokio::time::sleep(std::time::Duration::from_millis(1200)).await;
    assert_eq!(mgr.continuous_run(project, monday()).unwrap().len(), 1);
}
