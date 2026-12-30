//! Entrega do resultado de subtarefas a quem as invocou (ADR 0022).

mod scene;

use std::time::Duration;

use av_core::manager::{Limits, Manager, Reader};
use av_core::{DeliveryReason, DeliveryState, EventKind, Store, Task, TaskSpec, TaskStatus};
use scene::Scene;
use uuid::Uuid;

use DeliveryState::*;

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn duas_filhas_terminando_juntas_chegam_uma_vez_cada() {
    for _ in 0..5 {
        let s = Scene::new();
        let parent = s.submit("pai").await;
        let (a, b) = (s.delegate(parent.id, "dupla um"), s.delegate(parent.id, "dupla dois"));
        s.go("pai");
        s.at(parent.id, 1, TaskStatus::Waiting).await;
        s.go("dupla");
        s.until(parent.id, |t| t.status == TaskStatus::Completed).await;
        s.quiet().await;
        assert_eq!(s.states(parent.id), [(a, Delivered), (b, Delivered)]);
        let mut seen: Vec<Uuid> = s.delivered(parent.id).concat();
        seen.sort();
        let mut want = vec![a, b];
        want.sort();
        assert_eq!(seen, want, "nenhuma perdida nem repetida");
        assert_eq!(s.mgr.get_task(parent.id).unwrap().status, TaskStatus::Completed);
    }
}

#[tokio::test]
async fn a_primeira_chega_sem_esperar_a_segunda() {
    let s = Scene::new();
    let parent = s.submit("pai").await;
    let (a, b) = (s.delegate(parent.id, "a"), s.delegate(parent.id, "b"));
    s.go("pai");
    s.at(parent.id, 1, TaskStatus::Waiting).await;
    s.go("a");
    s.at(parent.id, 2, TaskStatus::Waiting).await;
    assert_eq!(s.states(parent.id), [(a, Delivered), (b, Pending)]);
    s.go("b");
    let done = s.at(parent.id, 3, TaskStatus::Completed).await;
    assert_eq!(s.delivered(done.id), [vec![a], vec![b]]);
    // A entrega não é uma mensagem do usuário, e leva o id e a resposta.
    let events = s.mgr.events(parent.id, None).unwrap();
    assert_eq!(events.iter().filter(|e| matches!(e.kind, EventKind::UserMessage { .. })).count(), 1);
    let first = s.mgr.deliveries(parent.id).unwrap()[0].id.simple().to_string();
    let prompts = s.prompts();
    assert!(prompts.contains("não é uma mensagem do usuário") && prompts.contains("feito: a"), "{prompts}");
    assert!(prompts.contains(&first[..8]), "{prompts}");
}

#[tokio::test]
async fn filha_que_termina_com_o_pai_rodando_chega_no_fim_do_turno() {
    let s = Scene::new();
    let parent = s.submit("pai").await;
    let a = s.delegate(parent.id, "a");
    s.go("a");
    s.until(a, |t| t.status == TaskStatus::Completed).await;
    s.quiet().await;
    assert_eq!(s.mgr.get_task(parent.id).unwrap().turns, 1);
    assert_eq!(s.states(parent.id), [(a, Ready)]);
    s.go("pai");
    s.at(parent.id, 2, TaskStatus::Completed).await;
    assert_eq!(s.delivered(parent.id), [vec![a]]);
}

#[tokio::test]
async fn filha_que_espera_a_neta_ainda_nao_e_entregue() {
    let s = Scene::new();
    s.unmark("go-aviso");
    let parent = s.submit("pai").await;
    let child = s.delegate(parent.id, "filha");
    s.until(child, |t| t.status == TaskStatus::Running).await;
    let grand = s.delegate(child, "neta");
    s.go("pai");
    s.go("filha");
    s.at(parent.id, 1, TaskStatus::Waiting).await;
    s.at(child, 1, TaskStatus::Waiting).await;
    assert_eq!(s.states(parent.id), [(child, Pending)]);
    s.go("neta");
    s.at(child, 2, TaskStatus::Running).await;
    assert_eq!(s.mgr.get_task(parent.id).unwrap().turns, 1, "a filha ainda trabalha");
    s.go("aviso");
    s.at(child, 2, TaskStatus::Completed).await;
    s.at(parent.id, 2, TaskStatus::Completed).await;
    assert_eq!((s.delivered(child), s.delivered(parent.id)), (vec![vec![grand]], vec![vec![child]]));
}

#[tokio::test]
async fn queda_antes_de_a_cli_abrir_entrega_de_novo() {
    for resume in [false, true] {
        let limits = Limits { resume_interrupted: resume, ..Limits::default() };
        let mut s = Scene::with(limits);
        s.mark("mudo-aviso");
        let parent = s.submit("pai").await;
        let a = s.delegate(parent.id, "a");
        s.go("pai");
        s.at(parent.id, 1, TaskStatus::Waiting).await;
        s.go("a");
        s.at(parent.id, 2, TaskStatus::Running).await;
        assert_eq!(s.states(parent.id), [(a, Sending)], "só o primeiro evento da CLI confirma");
        s.mgr.shutdown().await;
        tokio::time::sleep(Duration::from_millis(200)).await;
        let Scene { dir, mgr } = s;
        drop(mgr);
        let _ = std::fs::remove_file(dir.path().join("mudo-aviso"));
        // O Runner solta a trava do banco ao terminar.
        let db = dir.path().join("av.db");
        for _ in 0..100 {
            match Store::open(&db) {
                Ok(store) => { drop(store); break }
                Err(_) => tokio::time::sleep(Duration::from_millis(20)).await,
            }
        }
        s = Scene { mgr: Scene::open(&dir, limits), dir };
        assert_eq!(s.states(parent.id), [(a, Ready)]);
        assert_eq!(s.mgr.get_task(parent.id).unwrap().status, TaskStatus::Failed);
        // A mensagem que continua uma interrompida começa com "A execução".
        s.go("A");
        assert_eq!(s.mgr.resume_interrupted(), usize::from(resume));
        s.mgr.resume_deliveries();
        if !resume {
            // O pai interrompido retém até o próximo turno que acabar bem.
            assert_eq!(s.states(parent.id), [(a, Held)]);
            s.go("siga");
            s.mgr.send_message(parent.id, "siga".into()).unwrap();
        }
        s.at(parent.id, 4, TaskStatus::Completed).await;
        s.quiet().await;
        assert_eq!(s.states(parent.id), [(a, Delivered)]);
        assert_eq!(s.mgr.get_task(parent.id).unwrap().turns, 4);
        // Uma antes da queda (não confirmada) e uma depois.
        assert_eq!(s.delivered(parent.id), [vec![a], vec![a]]);
    }
}

#[tokio::test]
async fn reinicio_com_entrega_pronta_abre_o_turno() {
    let s = Scene::new();
    let parent = s.submit("pai").await;
    let a = s.delegate(parent.id, "a");
    let cli = s.cli();
    s.go("pai");
    s.at(parent.id, 1, TaskStatus::Waiting).await;
    s.opened(a).await;
    std::fs::rename(&cli, s.dir.path().join("fora")).unwrap();
    s.go("a");
    s.at(parent.id, 1, TaskStatus::Blocked).await;
    let Scene { dir, mgr } = s;
    tokio::time::sleep(Duration::from_millis(100)).await;
    drop(mgr);
    // O daemon caiu entre a filha assentar e o pai ser acordado.
    let db = rusqlite::Connection::open(dir.path().join("av.db")).unwrap();
    db.execute_batch("UPDATE task_deliveries SET state = 'ready', reason = NULL").unwrap();
    drop(db);
    let s = Scene { mgr: Scene::open(&dir, Limits::default()), dir };
    assert_eq!(s.mgr.get_task(parent.id).unwrap().status, TaskStatus::Blocked);
    s.mgr.resume_deliveries();
    s.at(parent.id, 2, TaskStatus::Completed).await;
    assert_eq!(s.delivered(parent.id), [vec![a]]);
}

#[tokio::test]
async fn entrega_retida_em_banco_antigo_aguarda_pedido_e_retomada_ignora_tetos() {
    let s = Scene::new();
    let parent = s.submit("pai").await;
    let child = s.delegate(parent.id, "a");
    s.go("pai");
    s.at(parent.id, 1, TaskStatus::Waiting).await;
    s.opened(child).await;
    std::fs::rename(s.cli(), s.dir.path().join("fora")).unwrap();
    s.go("a");
    s.at(parent.id, 1, TaskStatus::Blocked).await;
    let Scene { dir, mgr } = s;
    drop(mgr);
    let db = rusqlite::Connection::open(dir.path().join("av.db")).unwrap();
    db.execute_batch(
        "UPDATE task_deliveries SET reason_code='cost_limit', reason='limite antigo';
         UPDATE tasks SET data=json_set(data, '$.max_cost_usd', 0.01);",
    ).unwrap();
    drop(db);
    let s = Scene { mgr: Scene::open(&dir, Limits::default()), dir };
    s.mgr.resume_deliveries();
    assert_eq!(s.states(parent.id), [(child, Held)]);
    let task = s.mgr.get_task(parent.id).unwrap();
    assert!(serde_json::to_value(task).unwrap().get("max_cost_usd").is_none());
    s.mgr.retry_deliveries(parent.id).unwrap();
    s.at(parent.id, 2, TaskStatus::Completed).await;
    assert_eq!(s.delivered(parent.id), [vec![child]]);
}

#[tokio::test]
async fn entrega_retida_bloqueia_o_pai_e_sai_quando_o_usuario_pede() {
    let s = Scene::new();
    let parent = s.submit("pai").await;
    let a = s.delegate(parent.id, "a");
    let b = s.delegate(parent.id, "b");
    let cli = s.cli();
    s.go("pai");
    s.at(parent.id, 1, TaskStatus::Waiting).await;
    s.opened(a).await;
    s.opened(b).await;
    std::fs::rename(&cli, s.dir.path().join("fora")).unwrap();
    s.go("a");
    s.at(parent.id, 1, TaskStatus::Blocked).await;
    let held = &s.mgr.deliveries(parent.id).unwrap()[0];
    assert_eq!((held.child, held.state), (a, Held));
    assert!(held.reason.as_deref().is_some_and(|r| !r.is_empty()), "{held:?}");
    assert_eq!(held.reason_code, Some(DeliveryReason::CliMissing));
    // Ainda sem a CLI: retida de novo, sem perder o registro.
    s.mgr.retry_deliveries(parent.id).unwrap();
    assert_eq!(s.states(parent.id), [(a, Held), (b, Pending)]);
    assert_eq!(s.mgr.get_task(parent.id).unwrap().status, TaskStatus::Blocked);
    Scene::write_cli(&s.dir);
    s.mgr.retry_deliveries(parent.id).unwrap();
    s.at(parent.id, 2, TaskStatus::Waiting).await;
    s.go("b");
    s.at(parent.id, 3, TaskStatus::Completed).await;
    assert_eq!(s.states(parent.id), [(a, Delivered), (b, Delivered)]);
}

#[tokio::test]
async fn pai_que_falhou_recebe_no_proximo_turno_bom() {
    let s = Scene::new();
    let parent = s.submit("pai").await;
    let a = s.delegate(parent.id, "a");
    s.mark("falha-pai");
    s.go("pai");
    s.at(parent.id, 1, TaskStatus::Failed).await;
    s.go("a");
    s.until(a, |t| t.status == TaskStatus::Completed).await;
    s.quiet().await;
    assert_eq!(s.states(parent.id), [(a, Held)]);
    assert_eq!(code(&s, parent.id), Some(DeliveryReason::ParentFailed));
    assert_eq!(s.mgr.get_task(parent.id).unwrap().status, TaskStatus::Failed);
    s.go("siga");
    s.mgr.send_message(parent.id, "siga".into()).unwrap();
    s.at(parent.id, 3, TaskStatus::Completed).await;
    assert_eq!(s.delivered(parent.id), [vec![a]]);
    assert_eq!(code(&s, parent.id), None, "entregue não tem motivo");
}

/// O motivo da primeira entrega.
fn code(s: &Scene, parent: uuid::Uuid) -> Option<DeliveryReason> {
    s.mgr.deliveries(parent).unwrap()[0].reason_code
}

#[tokio::test]
async fn cancelar_o_pai_descarta_as_entregas_e_ele_nao_acorda() {
    let s = Scene::new();
    let parent = s.submit("pai").await;
    let a = s.delegate(parent.id, "a");
    s.go("pai");
    s.at(parent.id, 1, TaskStatus::Waiting).await;
    s.until(a, |t| t.status == TaskStatus::Running).await;
    s.mgr.cancel(parent.id).unwrap();
    s.until(a, |t| t.status == TaskStatus::Cancelled).await;
    s.quiet().await;
    s.at(parent.id, 1, TaskStatus::Cancelled).await;
    assert_eq!(s.states(parent.id), [(a, Dropped)]);
    assert_eq!(code(&s, parent.id), Some(DeliveryReason::ParentCancelled));
}

#[tokio::test]
async fn filha_cancelada_pelo_usuario_chega_dizendo_para_nao_recriar() {
    let s = Scene::new();
    let parent = s.submit("pai").await;
    let a = s.delegate(parent.id, "a");
    s.until(a, |t| t.status == TaskStatus::Running).await;
    s.go("pai");
    s.at(parent.id, 1, TaskStatus::Waiting).await;
    s.mgr.cancel(a).unwrap();
    s.at(parent.id, 2, TaskStatus::Completed).await;
    assert!(s.prompts().contains("cancelada pelo usuário, não recrie"), "{}", s.prompts());
    assert!(s.mgr.deliveries(parent.id).unwrap()[0].cancelled_by_user);
}

#[tokio::test]
async fn filha_cancelada_pelo_proprio_pai_nao_o_acorda() {
    let s = Scene::new();
    let parent = s.submit("pai").await;
    let a = s.delegate(parent.id, "a");
    s.until(a, |t| t.status == TaskStatus::Running).await;
    av_core::orchestration::call(&s.mgr, parent.id, "cancel", &serde_json::json!({ "id": a })).await.unwrap();
    s.until(a, |t| t.status == TaskStatus::Cancelled).await;
    s.go("pai");
    s.at(parent.id, 1, TaskStatus::Completed).await;
    assert_eq!(s.states(parent.id), [(a, Dropped)]);
    assert_eq!(code(&s, parent.id), Some(DeliveryReason::CancelledByParent));
}

#[tokio::test]
async fn filha_apagada_chega_com_o_motivo() {
    let s = Scene::new();
    let cli = s.cli();
    let parent = s.submit("pai").await;
    let a = s.delegate(parent.id, "a");
    s.go("pai");
    s.at(parent.id, 1, TaskStatus::Waiting).await;
    s.opened(a).await;
    std::fs::rename(&cli, s.dir.path().join("fora")).unwrap();
    s.go("a");
    s.at(parent.id, 1, TaskStatus::Blocked).await;
    s.mgr.delete_task(a).unwrap();
    Scene::write_cli(&s.dir);
    s.mgr.retry_deliveries(parent.id).unwrap();
    s.at(parent.id, 2, TaskStatus::Completed).await;
    assert!(s.prompts().contains("apagada"), "{}", s.prompts());
    // Apagar o pai apaga as linhas dele.
    s.mgr.delete_task(parent.id).unwrap();
    let db = rusqlite::Connection::open(s.dir.path().join("av.db")).unwrap();
    assert_eq!(db.query_row("SELECT COUNT(*) FROM task_deliveries", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
}

#[tokio::test]
async fn send_cria_outra_entrega_e_mensagem_do_usuario_continua_a_mesma() {
    use av_core::orchestration::call;
    let s = Scene::new();
    let parent = s.submit("pai").await;
    let a = s.delegate(parent.id, "a");
    s.go("a");
    let read = call(&s.mgr, parent.id, "wait", &serde_json::json!({})).await.unwrap();
    assert!(read.contains(&a.to_string()), "{read}");
    assert_eq!(s.states(parent.id), [(a, Read)]);
    call(&s.mgr, parent.id, "send", &serde_json::json!({ "id": a, "message": "ajuste" })).await.unwrap();
    assert_eq!(s.states(parent.id), [(a, Read), (a, Pending)]);
    s.go("pai");
    s.at(parent.id, 1, TaskStatus::Waiting).await;
    s.go("ajuste");
    s.at(parent.id, 2, TaskStatus::Completed).await;
    assert_eq!(s.states(parent.id), [(a, Read), (a, Delivered)]);

    // O usuário fala com a filha com a entrega em aberto: a mesma entrega sai quando ela assentar de novo.
    let s = Scene::new();
    let parent = s.submit("pai").await;
    let a = s.delegate(parent.id, "a");
    s.go("a");
    s.until(a, |t| t.status == TaskStatus::Completed).await;
    s.mgr.send_message(a, "usuario".into()).unwrap();
    s.go("pai");
    s.at(parent.id, 1, TaskStatus::Waiting).await;
    assert_eq!(s.states(parent.id), [(a, Pending)]);
    s.go("usuario");
    s.at(parent.id, 2, TaskStatus::Completed).await;
    assert_eq!(s.states(parent.id), [(a, Delivered)]);
    // Sem entrega em aberto, a conversa do usuário com a filha não acorda o pai.
    s.mgr.send_message(a, "usuario".into()).unwrap();
    s.at(a, 3, TaskStatus::Completed).await;
    s.quiet().await;
    assert_eq!(s.mgr.get_task(parent.id).unwrap().turns, 2);
    // Nem o reenvio dele.
    let again = s.mgr.retry(a).unwrap();
    s.until(again.id, |t| t.status == TaskStatus::Completed).await;
    s.quiet().await;
    assert_eq!(s.states(parent.id).len(), 1);
}

#[tokio::test]
async fn wait_volta_na_primeira_e_nao_repete_o_que_ja_mostrou() {
    let s = Scene::new();
    let parent = s.submit("pai").await;
    let (a, b) = (s.delegate(parent.id, "a"), s.delegate(parent.id, "b"));
    let reader = Reader::Task(parent.id);
    let wait = |secs: f64| {
        let (mgr, reader) = (s.mgr.clone(), reader.clone());
        async move {
            let (done, pending) = mgr.wait_first(&reader, &[a, b], Duration::from_secs_f64(secs)).await.unwrap();
            let ids = |list: Vec<Task>| list.iter().map(|t| t.id).collect::<Vec<_>>();
            (ids(done), ids(pending))
        }
    };
    assert_eq!(wait(0.05).await, (vec![], vec![a, b]));
    s.go("a");
    assert_eq!(wait(5.0).await, (vec![a], vec![b]));
    // Já vista: espera a outra em vez de devolver a mesma na hora.
    assert_eq!(wait(0.2).await, (vec![], vec![b]));
    s.go("b");
    assert_eq!(wait(5.0).await, (vec![b], vec![]));
    assert_eq!(wait(5.0).await, (vec![], vec![]));
    s.go("pai");
    s.at(parent.id, 1, TaskStatus::Completed).await;
    s.quiet().await;
    assert_eq!(s.mgr.get_task(parent.id).unwrap().turns, 1, "o que foi lido não acorda o pai");

    // `result` também conta como leitura.
    let parent = s.submit("outro").await;
    let c = s.delegate(parent.id, "c");
    s.go("c");
    s.until(c, |t| t.status == TaskStatus::Completed).await;
    av_core::orchestration::call(&s.mgr, parent.id, "result", &serde_json::json!({ "id": c })).await.unwrap();
    s.go("outro");
    s.at(parent.id, 1, TaskStatus::Completed).await;
    assert_eq!(s.states(parent.id), [(c, Read)]);
}

#[tokio::test]
async fn wait_do_terminal_lembra_o_que_ja_mostrou_mesmo_depois_de_reiniciar() {
    use av_core::orchestration::call_from_terminal;
    let s = Scene::new();
    let cwd = s.dir.path().join("cwd").canonicalize().unwrap().display().to_string();
    s.mgr.add_project(&cwd, None).unwrap();
    let caller = s.mgr.terminal_caller("sessao-um", "kiro-cli", &cwd).unwrap().unwrap();
    let mut ids = Vec::new();
    for name in ["a", "b"] {
        let args = serde_json::json!({ "agent": "claude", "prompt": name, "isolated": false });
        let text = call_from_terminal(&s.mgr, &caller, "delegate", &args).await.unwrap();
        let out: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert!(out["note"].is_null(), "o terminal não é acordado");
        ids.push(out["id"].as_str().unwrap().to_owned());
    }
    let wait = |mgr: Manager, secs: f64| {
        let caller = caller.clone();
        async move {
            let text = call_from_terminal(&mgr, &caller, "wait", &serde_json::json!({ "timeout_seconds": secs })).await.unwrap();
            let v: serde_json::Value = serde_json::from_str(&text).unwrap();
            let tasks: Vec<String> = v["tasks"].as_array().unwrap().iter().map(|t| t["id"].as_str().unwrap().to_owned()).collect();
            (v["done"].as_bool().unwrap(), tasks)
        }
    };
    s.go("a");
    assert_eq!(wait(s.mgr.clone(), 5.0).await, (false, vec![ids[0].clone()]));
    s.go("b");
    assert_eq!(wait(s.mgr.clone(), 5.0).await, (true, vec![ids[1].clone()]));
    assert_eq!(wait(s.mgr.clone(), 1.0).await, (true, vec![]));
    assert!(s.mgr.deliveries(ids[0].parse().unwrap()).unwrap().is_empty(), "terminal não tem entrega");
    let Scene { dir, mgr } = s;
    tokio::time::sleep(Duration::from_millis(100)).await;
    drop(mgr);
    let again = Scene::open(&dir, Limits::default());
    assert_eq!(wait(again, 1.0).await, (true, vec![]));
}

#[tokio::test]
async fn projeto_pausado_segura_a_entrega_ate_retomar() {
    let s = Scene::new();
    let cwd = s.dir.path().join("cwd").canonicalize().unwrap().display().to_string();
    let project = s.mgr.add_project(&cwd, None).unwrap();
    let parent = s.submit("pai").await;
    let a = s.delegate(parent.id, "a");
    s.go("pai");
    s.at(parent.id, 1, TaskStatus::Waiting).await;
    s.mgr.set_project_paused(project.id, true).unwrap();
    s.go("a");
    s.until(a, |t| t.status == TaskStatus::Completed).await;
    s.quiet().await;
    assert_eq!(s.states(parent.id), [(a, Ready)]);
    s.at(parent.id, 1, TaskStatus::Waiting).await;
    s.mgr.set_project_paused(project.id, false).unwrap();
    s.at(parent.id, 2, TaskStatus::Completed).await;
}

#[tokio::test]
async fn pai_sem_vaga_acorda_mesmo_assim() {
    let s = Scene::with(Limits { max_running: Some(1), ..Limits::default() });
    let parent = s.submit("pai").await;
    s.delegate(parent.id, "a");
    s.go("pai");
    s.at(parent.id, 1, TaskStatus::Waiting).await;
    let other = s.submit("ocupa").await;
    s.go("a");
    s.at(parent.id, 2, TaskStatus::Completed).await;
    assert_eq!(s.mgr.get_task(other.id).unwrap().status, TaskStatus::Running);
    s.go("ocupa");
    s.until(other.id, |t| t.status == TaskStatus::Completed).await;
}

#[tokio::test]
async fn revisao_automatica_e_after_esperam_assentar_e_a_revisao_nao_e_entregue() {
    let s = Scene::new();
    s.git();
    let input = serde_json::from_value(serde_json::json!({ "name": "Revisor da entrega", "agent": "claude_code", "autonomy": "read_only" }));
    let reviewer = s.mgr.create_preset(input.unwrap()).unwrap();
    let parent = s.submit_spec(TaskSpec { isolated: true, review_with: Some(reviewer.id), ..s.spec("pai") }).await;
    let next = s.mgr.submit(TaskSpec { after: Some(parent.id), ..s.spec("depois") }).unwrap();
    s.go("depois");
    let a = s.delegate(parent.id, "a");
    s.go("pai");
    s.at(parent.id, 1, TaskStatus::Waiting).await;
    s.quiet().await;
    assert_eq!(s.mgr.children(parent.id).unwrap().len(), 1, "a revisão espera o trabalho acabar");
    assert_eq!(s.mgr.get_task(next.id).unwrap().status, TaskStatus::Queued);
    s.go("a");
    s.go("Revise");
    s.at(parent.id, 2, TaskStatus::Review).await;
    s.until(next.id, |t| t.status == TaskStatus::Completed).await;
    let review = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if let Some(t) = s.mgr.children(parent.id).unwrap().into_iter().find(|t| t.id != a) { return t }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("a revisão começa quando assenta");
    s.until(review.id, |t| t.status == TaskStatus::Completed).await;
    s.quiet().await;
    // A revisão não vira entrega: nem turno novo no pai, nem outra revisão por causa dela.
    assert_eq!(s.mgr.get_task(parent.id).unwrap().turns, 2);
    assert_eq!(s.mgr.children(parent.id).unwrap().len(), 2);
    assert_eq!(s.states(parent.id), [(a, Delivered)]);
}

#[tokio::test]
async fn declaracao_do_item_vale_depois_do_turno_de_entrega_mas_nao_da_mensagem_do_usuario() {
    use av_core::work::{WorkFields, WorkKind, WorkStatus};
    for by_user in [false, true] {
        let s = Scene::new();
        let cwd = s.dir.path().join("cwd").canonicalize().unwrap().display().to_string();
        let project = s.mgr.add_project(&cwd, None).unwrap();
        let fields = WorkFields { title: "Entrega".into(), criteria: vec!["passou".into()], ..Default::default() };
        let item = s.mgr.create_work_item(project.id, WorkKind::Task, fields).unwrap();
        let options = av_core::SubmitOptions { work_id: Some(item.id), ..Default::default() };
        let (task, _) = s.mgr.submit_with(s.spec("pai"), options).unwrap();
        s.until(task.id, |t| t.status == TaskStatus::Running).await;
        let a = s.delegate(task.id, "a");
        let token = s.mgr.issue_task_token_for_tests(task.id);
        s.mgr.report_work(task.id, &token, None, Some(vec!["passou".into()])).unwrap();
        s.go("pai");
        s.at(task.id, 1, TaskStatus::Waiting).await;
        assert_eq!(s.mgr.work_item(project.id, item.id).unwrap().status, WorkStatus::InProgress);
        if by_user {
            s.go("usuario");
            s.mgr.send_message(task.id, "usuario".into()).unwrap();
            s.at(task.id, 2, TaskStatus::Waiting).await;
        }
        s.go("a");
        s.at(task.id, if by_user { 3 } else { 2 }, TaskStatus::Completed).await;
        let status = s.mgr.work_item(project.id, item.id).unwrap().status;
        assert_eq!(status, if by_user { WorkStatus::InProgress } else { WorkStatus::Accepted });
        assert_eq!(s.states(task.id), [(a, Delivered)]);
    }
}

#[tokio::test]
async fn cli_muda_confirma_no_fim_e_nao_abre_turno_atras_de_turno() {
    // A CLI sai bem sem escrever um evento sequer: confirma no fim, e não abre turno atrás de turno.
    let s = Scene::new();
    let parent = s.submit("pai").await;
    let a = s.delegate(parent.id, "a");
    s.go("pai");
    s.at(parent.id, 1, TaskStatus::Waiting).await;
    s.until(a, |t| t.status == TaskStatus::Running).await;
    av_fake_cli::sh(&s.dir.path().join("cli"), "cat >/dev/null");
    s.go("a");
    s.at(parent.id, 2, TaskStatus::Completed).await;
    s.quiet().await;
    assert_eq!(s.mgr.get_task(parent.id).unwrap().turns, 2);
    assert_eq!(s.states(parent.id), [(a, Delivered)]);
}

#[tokio::test]
async fn turno_de_entrega_nao_refaz_a_espera_pela_tarefa_anterior() {
    let s = Scene::new();
    s.go("antes");
    let before = s.mgr.submit(s.spec("antes")).unwrap();
    s.until(before.id, |t| t.status == TaskStatus::Completed).await;
    let parent = s.submit_spec(TaskSpec { after: Some(before.id), ..s.spec("pai") }).await;
    let a = s.delegate(parent.id, "a");
    s.go("pai");
    s.at(parent.id, 1, TaskStatus::Waiting).await;
    // Apagada: numa mensagem do usuário, a espera refeita cancelaria o turno.
    s.mgr.delete_task(before.id).unwrap();
    s.go("a");
    s.at(parent.id, 2, TaskStatus::Completed).await;
    assert_eq!(s.states(parent.id), [(a, Delivered)]);
}

#[tokio::test]
async fn cancelamento_do_usuario_nao_gruda_no_turno_seguinte() {
    let s = Scene::new();
    let parent = s.submit("pai").await;
    let a = s.delegate(parent.id, "a");
    s.until(a, |t| t.session_id.is_some()).await;
    s.mgr.cancel(a).unwrap();
    s.until(a, |t| t.status == TaskStatus::Cancelled).await;
    assert!(s.mgr.deliveries(parent.id).unwrap()[0].cancelled_by_user);
    s.mgr.send_message(a, "usuario".into()).unwrap();
    assert!(!s.mgr.deliveries(parent.id).unwrap()[0].cancelled_by_user);
    s.mgr.cancel(parent.id).unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn doze_prontas_com_o_pai_ocupado_chegam_em_dois_turnos() {
    let s = Scene::with(Limits { max_active: 12, ..Limits::default() });
    let parent = s.submit("pai").await;
    let ids: Vec<Uuid> = (0..12).map(|i| s.delegate(parent.id, &format!("t{i}"))).collect();
    for (i, id) in ids.iter().enumerate() {
        s.go(&format!("t{i}"));
        s.until(*id, |t| t.status == TaskStatus::Completed).await;
    }
    assert!(s.states(parent.id).iter().all(|(_, state)| *state == Ready));
    s.go("pai");
    s.at(parent.id, 3, TaskStatus::Completed).await;
    s.quiet().await;
    let turns = s.delivered(parent.id);
    assert_eq!(turns.iter().map(Vec::len).collect::<Vec<_>>(), [10, 2]);
    // Na ordem em que terminaram, sem perder nem repetir.
    assert_eq!(turns.concat(), ids);
    assert!(s.states(parent.id).iter().all(|(_, state)| *state == Delivered));
    assert_eq!(s.mgr.get_task(parent.id).unwrap().turns, 3);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn entrega_com_o_terminal_aberto_espera_ele_fechar() {
    let s = Scene::new();
    let parent = s.submit("pai").await;
    let a = s.delegate(parent.id, "a");
    s.go("pai");
    s.at(parent.id, 1, TaskStatus::Waiting).await;
    let _turn = s.mgr.begin_terminal_turn(parent.id).unwrap().expect("turno no terminal");
    s.go("a");
    s.until(a, |t| t.status == TaskStatus::Completed).await;
    s.quiet().await;
    s.at(parent.id, 2, TaskStatus::Running).await;
    assert_eq!(s.states(parent.id), [(a, Ready)]);
    assert!(s.delivered(parent.id).is_empty(), "uma segunda CLI abriria na mesma sessão");
    s.mgr.end_terminal_turn(parent.id, Some(0), false).await;
    s.at(parent.id, 3, TaskStatus::Completed).await;
    s.quiet().await;
    assert_eq!((s.delivered(parent.id), s.states(parent.id)), (vec![vec![a]], vec![(a, Delivered)]));
    assert_eq!(s.mgr.get_task(parent.id).unwrap().turns, 3);
}

#[tokio::test]
async fn comunicacao_mostra_a_entrega_como_relatorio_da_filha() {
    use av_core::comms::{Confidence, MessageStatus, NodeRef};
    let s = Scene::new();
    s.mark("mudo-aviso");
    let parent = s.submit("pai").await;
    let a = s.delegate(parent.id, "a");
    let quiet = s.delegate(parent.id, "b");
    s.go("pai");
    s.at(parent.id, 1, TaskStatus::Waiting).await;
    s.go("a");
    s.at(parent.id, 2, TaskStatus::Running).await;
    let reports = |messages: &[av_core::comms::AgentMessage]| messages.iter().filter(|m| m.handback).cloned().collect::<Vec<_>>();
    let [sent] = &reports(&s.mgr.task_comms(parent.id).unwrap().messages)[..] else { panic!() };
    assert_eq!((sent.status, sent.read_at), (MessageStatus::Sent, None), "a CLI ainda não confirmou");
    s.unmark("mudo-aviso");
    s.at(parent.id, 2, TaskStatus::Waiting).await;
    let view = s.mgr.task_comms(parent.id).unwrap();
    let [got] = &reports(&view.messages)[..] else { panic!("{view:?}") };
    assert_eq!((got.from.clone(), got.to.clone()), (Some(NodeRef::Task { id: a }), Some(NodeRef::Task { id: parent.id })));
    assert_eq!((got.body.as_deref(), got.status, got.confidence), (Some("feito: a"), MessageStatus::Read, Confidence::Exact));
    // As instruções do pai também são mensagens: uma para cada filha.
    let instructions: Vec<_> = view.messages.iter().filter(|m| m.tag == Some(av_core::comms::MessageTag::Instruction)).map(|m| m.to.clone()).collect();
    // Em qualquer ordem: as duas delegações podem sair no mesmo instante do relógio.
    assert_eq!(instructions.len(), 2, "{instructions:?}");
    assert!(instructions.contains(&Some(NodeRef::Task { id: a })) && instructions.contains(&Some(NodeRef::Task { id: quiet })));
    // A filha vê o que passou por ela; a irmã, só a instrução que recebeu.
    let with = |id| view.messages.iter().filter(|m| [&m.from, &m.to].contains(&&Some(NodeRef::Task { id }))).cloned().collect::<Vec<_>>();
    assert_eq!(s.mgr.task_comms(a).unwrap().messages, with(a));
    assert_eq!(s.mgr.task_comms(quiet).unwrap().messages, with(quiet));
    assert_eq!(s.mgr.comms_tree(&NodeRef::Task { id: a }).unwrap().messages, view.messages);
    s.mgr.cancel(parent.id).unwrap();
}

#[tokio::test]
async fn aviso_da_filha_chega_no_wait_e_de_carona_na_entrega() {
    use av_core::orchestration::{call, notify_parent};
    let s = Scene::new();
    let parent = s.submit("pai").await;
    let a = s.delegate(parent.id, "a");
    s.until(a, |t| t.status == TaskStatus::Running).await;
    notify_parent(&s.mgr, a, &serde_json::json!({ "text": "mudei a API de login" })).await.unwrap();
    let read = call(&s.mgr, parent.id, "wait", &serde_json::json!({ "timeout_seconds": 0 })).await.unwrap();
    assert!(read.contains("mudei a API de login"), "{read}");
    // O pai não avisa a si mesmo: só quem foi delegado tem a quem avisar.
    assert!(notify_parent(&s.mgr, parent.id, &serde_json::json!({ "text": "x" })).await.is_err());

    // O que chega depois do `wait` vai junto com a entrega do resultado.
    notify_parent(&s.mgr, a, &serde_json::json!({ "text": "achei um bug fora do escopo" })).await.unwrap();
    s.go("pai");
    s.at(parent.id, 1, TaskStatus::Waiting).await;
    s.go("a");
    s.at(parent.id, 2, TaskStatus::Completed).await;
    let prompts = s.prompts();
    assert!(prompts.contains("achei um bug fora do escopo"), "{prompts}");
    assert_eq!(prompts.matches("mudei a API de login").count(), 0, "o aviso já lido não se repete");
    // A CLI confirmou o turno de entrega: o aviso que ele levou ficou lido.
    assert!(s.mgr.task_notes(parent.id).unwrap().iter().all(|n| n.read_at.is_some()));
}

#[tokio::test]
async fn filha_que_termina_perguntando_avisa_o_pai_e_o_proximo_turno_limpa_a_pergunta() {
    let s = Scene::new();
    s.mark("pergunta-a");
    let parent = s.submit("pai").await;
    let a = s.delegate(parent.id, "a");
    s.go("pai");
    s.at(parent.id, 1, TaskStatus::Waiting).await;
    s.go("a");
    s.at(parent.id, 2, TaskStatus::Completed).await;
    let child = s.mgr.get_task(a).unwrap();
    assert!(child.asking);
    assert_eq!(child.summary.as_deref(), Some("Pergunta: qual porta usar em a?"));
    let prompts = s.prompts();
    assert!(prompts.contains("TERMINOU COM UMA PERGUNTA"), "{prompts}");
    // Chegou por turno de entrega: na comunicação é pergunta, não relatório final.
    let asked = s.mgr.task_comms(parent.id).unwrap().messages.into_iter().find(|m| m.from == Some(av_core::comms::NodeRef::Task { id: a })).unwrap();
    assert_eq!((asked.tag, asked.handback), (Some(av_core::comms::MessageTag::Question), false));
    let read = av_core::orchestration::call(&s.mgr, parent.id, "result", &serde_json::json!({ "id": a })).await.unwrap();
    assert!(read.contains("TERMINOU COM UMA PERGUNTA"), "{read}");

    // A resposta abre outro turno, que não é mais uma pergunta.
    s.unmark("pergunta-a");
    s.mgr.send_message(a, "a resposta: use 8080".into()).unwrap();
    s.until(a, |t| t.turns == 2 && t.status.is_settled()).await;
    let child = s.mgr.get_task(a).unwrap();
    assert_eq!((child.asking, child.summary.as_deref()), (false, Some("feito: a")));
}

#[tokio::test]
async fn pergunta_na_worktree_nao_chama_a_revisao_automatica() {
    let s = Scene::new();
    s.git();
    s.mark("pergunta-pai");
    let input = serde_json::from_value(serde_json::json!({ "name": "Revisor da pergunta", "agent": "claude_code", "autonomy": "read_only" }));
    let reviewer = s.mgr.create_preset(input.unwrap()).unwrap();
    let task = s.submit_spec(TaskSpec { isolated: true, review_with: Some(reviewer.id), ..s.spec("pai") }).await;
    s.go("pai");
    s.go("Revise");
    let done = s.until(task.id, |t| t.status == TaskStatus::Review).await;
    s.quiet().await;
    assert!(done.asking);
    assert!(s.mgr.children(task.id).unwrap().is_empty(), "perguntar não é terminar: nada a revisar");
}

#[tokio::test]
async fn a_encadeada_espera_a_resposta_de_quem_terminou_perguntando() {
    let s = Scene::new();
    s.mark("pergunta-pai");
    let first = s.submit("pai").await;
    let next = s.mgr.submit(TaskSpec { after: Some(first.id), ..s.spec("b") }).unwrap();
    s.go("pai");
    s.until(first.id, |t| t.status == TaskStatus::Completed && t.asking).await;
    // Dá tempo de uma espera errada passar.
    tokio::time::sleep(std::time::Duration::from_millis(400)).await;
    assert_eq!(s.mgr.get_task(next.id).unwrap().status, TaskStatus::Queued, "a pergunta não é o fim do trabalho");

    s.unmark("pergunta-pai");
    s.unmark("go-pai");
    s.mgr.send_message(first.id, "pai use a A".into()).unwrap();
    s.go("pai");
    s.go("b");
    s.until(next.id, |t| t.status == TaskStatus::Completed).await;
    assert!(!s.mgr.get_task(first.id).unwrap().asking);
}

#[tokio::test]
async fn pergunta_deixa_o_item_esperando_e_o_turno_seguinte_o_retoma() {
    use av_core::work::{WorkFields, WorkKind, WorkStatus};
    let s = Scene::new();
    s.mark("pergunta-pai");
    let cwd = s.dir.path().join("cwd").canonicalize().unwrap().display().to_string();
    let project = s.mgr.add_project(&cwd, None).unwrap();
    let fields = WorkFields { title: "Entrega".into(), criteria: vec!["passou".into()], ..Default::default() };
    let item = s.mgr.create_work_item(project.id, WorkKind::Task, fields).unwrap();
    let options = av_core::SubmitOptions { work_id: Some(item.id), ..Default::default() };
    let (task, _) = s.mgr.submit_with(s.spec("pai"), options).unwrap();
    s.go("pai");
    s.until(task.id, |t| t.status == TaskStatus::Completed).await;
    let waiting = s.mgr.work_item(project.id, item.id).unwrap();
    assert_eq!(waiting.status, WorkStatus::Waiting);
    assert_eq!(waiting.note.as_deref(), Some("Pergunta: qual porta usar em pai?"));

    s.unmark("pergunta-pai");
    s.unmark("go-pai");
    s.mgr.send_message(task.id, "pai use 8080".into()).unwrap();
    s.until(task.id, |t| t.status == TaskStatus::Running).await;
    assert_eq!(s.mgr.work_item(project.id, item.id).unwrap().status, WorkStatus::InProgress);
    s.go("pai");
    s.until(task.id, |t| t.turns == 2 && t.status.is_settled()).await;
    assert!(!s.mgr.get_task(task.id).unwrap().asking);
}

#[tokio::test]
async fn comunicacao_mostra_instrucoes_aviso_pergunta_e_resposta_sem_turno_de_entrega() {
    use av_core::comms::MessageTag;
    use av_core::orchestration::{call, notify_parent};
    let s = Scene::new();
    s.mark("pergunta-a");
    let parent = s.submit("pai").await;
    let a = s.delegate(parent.id, "a porta");
    s.until(a, |t| t.status == TaskStatus::Running).await;
    notify_parent(&s.mgr, a, &serde_json::json!({ "text": "comecei" })).await.unwrap();
    s.go("a");
    // O pai segue no primeiro turno: lê pelo `wait` e responde com `send`.
    let read = call(&s.mgr, parent.id, "wait", &serde_json::json!({ "timeout_seconds": 5 })).await.unwrap();
    assert!(read.contains("TERMINOU COM UMA PERGUNTA"), "{read}");
    s.unmark("pergunta-a");
    call(&s.mgr, parent.id, "send", &serde_json::json!({ "id": a, "message": "a use 8080" })).await.unwrap();
    s.until(a, |t| t.turns == 2 && t.status.is_settled()).await;
    call(&s.mgr, parent.id, "wait", &serde_json::json!({ "timeout_seconds": 5 })).await.unwrap();

    let view = s.mgr.task_comms(parent.id).unwrap();
    let got: Vec<(Option<MessageTag>, bool, Option<String>)> =
        view.messages.iter().map(|m| (m.tag, m.handback, m.body.clone())).collect();
    assert_eq!(got, [
        (Some(MessageTag::User), false, Some("pai".into())),
        (Some(MessageTag::Instruction), false, Some("a porta".into())),
        (Some(MessageTag::Notice), false, Some("comecei".into())),
        (Some(MessageTag::Question), false, Some("Pergunta: qual porta usar em a?".into())),
        (Some(MessageTag::Instruction), false, Some("a use 8080".into())),
        (None, true, Some("feito: a".into())),
    ]);
    assert!(view.messages.iter().all(|m| m.read_at.is_some()), "o pai viu tudo pelo wait");
    assert_eq!(s.mgr.get_task(parent.id).unwrap().turns, 1, "sem turno de entrega");
}

async fn finding(s: &Scene, child: Uuid, severity: &str, problem: &str) {
    let args = serde_json::json!({ "severity": severity, "problem": problem });
    av_core::orchestration::report_finding(&s.mgr, child, &args).await.unwrap();
}

#[tokio::test]
async fn achado_grave_acorda_o_pai_parado_e_os_proximos_vao_juntos() {
    let s = Scene::with(Limits { finding_group_ms: 300, max_finding_wakes: 1, ..Limits::default() });
    let parent = s.submit("pai").await;
    let a = s.delegate(parent.id, "a");
    s.until(a, |t| t.status == TaskStatus::Running).await;
    s.go("pai");
    s.at(parent.id, 1, TaskStatus::Waiting).await;
    finding(&s, a, "medium", "nome confuso").await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(s.mgr.get_task(parent.id).unwrap().turns, 1, "o médio não abre turno");
    finding(&s, a, "high", "perde dados").await;
    finding(&s, a, "high", "trava ao abrir").await;
    // Um turno só, e o pai volta a esperar o resultado.
    s.at(parent.id, 2, TaskStatus::Waiting).await;
    let prompts = s.prompts();
    for text in ["[achado, gravidade média]: nome confuso", "[achado, gravidade grave]: perde dados", "trava ao abrir"] {
        assert_eq!(prompts.matches(text).count(), 1, "{prompts}");
    }
    assert!(s.mgr.task_notes(parent.id).unwrap().iter().all(|n| n.read_at.is_some()));
    // Passou do limite desta subtarefa: o próximo vai com o resultado.
    finding(&s, a, "high", "outro grave").await;
    tokio::time::sleep(Duration::from_millis(600)).await;
    assert_eq!(s.mgr.get_task(parent.id).unwrap().turns, 2);
    s.go("a");
    s.at(parent.id, 3, TaskStatus::Completed).await;
    assert_eq!(s.prompts().matches("outro grave").count(), 1);
    assert_eq!(s.delivered(parent.id), [vec![], vec![a]]);
}

#[tokio::test]
async fn achado_grave_nao_acorda_com_o_limite_zero_nem_quem_ja_nao_espera() {
    let s = Scene::with(Limits { finding_group_ms: 10, max_finding_wakes: 0, ..Limits::default() });
    let parent = s.submit("pai").await;
    let a = s.delegate(parent.id, "a");
    s.go("pai");
    s.at(parent.id, 1, TaskStatus::Waiting).await;
    finding(&s, a, "high", "perde dados").await;
    s.quiet().await;
    assert_eq!(s.mgr.get_task(parent.id).unwrap().turns, 1);
    s.mgr.set_subtask_limits(serde_json::from_value(serde_json::json!({ "max_finding_wakes": 3 })).unwrap()).unwrap();
    s.go("a");
    s.at(parent.id, 2, TaskStatus::Completed).await;
    // O usuário continua a subtarefa por conta própria: o pai não espera mais nada dela.
    s.unmark("go-a");
    s.mgr.send_message(a, "a mais".into()).unwrap();
    s.until(a, |t| t.status == TaskStatus::Running).await;
    finding(&s, a, "high", "outro").await;
    s.quiet().await;
    assert_eq!(s.mgr.get_task(parent.id).unwrap().turns, 2);
    s.go("a");
}

#[tokio::test]
async fn sem_a_sessao_viva_o_achado_grave_abre_o_turno_seguinte() {
    let s = Scene::with(Limits { finding_group_ms: 10, ..Limits::default() });
    let parent = s.submit("pai").await;
    let a = s.delegate(parent.id, "a");
    s.until(a, |t| t.status == TaskStatus::Running).await;
    finding(&s, a, "high", "perde dados").await;
    s.quiet().await;
    assert_eq!(s.mgr.get_task(parent.id).unwrap().turns, 1);
    s.go("pai");
    s.at(parent.id, 2, TaskStatus::Waiting).await;
    assert!(s.prompts().contains("perde dados"));
    s.go("a");
}

#[tokio::test]
async fn send_a_filha_rodando_sem_sessao_viva_abre_o_turno_seguinte_e_so_ele_e_entregue() {
    let s = Scene::new();
    let parent = s.submit("pai").await;
    let a = s.delegate(parent.id, "a");
    s.until(a, |t| t.session_id.is_some()).await;
    let args = serde_json::json!({ "id": a, "message": "a de novo, com a porta 8080" });
    let answer = av_core::orchestration::call(&s.mgr, parent.id, "send", &args).await.unwrap();
    assert!(answer.contains("abre outro turno quando este acabar"), "{answer}");
    s.go("pai");
    s.at(parent.id, 1, TaskStatus::Waiting).await;
    s.go("a");
    s.until(a, |t| t.turns == 2 && t.status == TaskStatus::Completed).await;
    s.at(parent.id, 2, TaskStatus::Completed).await;
    s.quiet().await;
    assert_eq!(s.delivered(parent.id), [vec![a]], "o resultado do meio não é o final");
    assert!(s.prompts().contains("porta 8080") && s.mgr.get_task(a).unwrap().queue.is_empty());
}

#[tokio::test]
async fn filha_que_falha_devolve_o_fim_e_esquece_a_instrucao_que_esperava() {
    let s = Scene::new();
    s.mark("falha-a");
    let parent = s.submit("pai").await;
    let a = s.delegate(parent.id, "a");
    s.until(a, |t| t.session_id.is_some()).await;
    let args = serde_json::json!({ "id": a, "message": "a mais" });
    av_core::orchestration::call(&s.mgr, parent.id, "send", &args).await.unwrap();
    s.go("a");
    let failed = s.until(a, |t| t.status == TaskStatus::Failed && t.queue.is_empty()).await;
    assert_eq!(failed.turns, 1);
    s.go("pai");
    s.at(parent.id, 2, TaskStatus::Completed).await;
    assert_eq!(s.delivered(parent.id), [vec![a]]);
}

#[tokio::test]
async fn aviso_que_a_irma_nao_leu_volta_a_quem_delegou() {
    use av_core::orchestration::sibling;
    let s = Scene::new();
    let parent = s.submit("pai").await;
    let (a, b) = (s.delegate(parent.id, "a"), s.delegate(parent.id, "b"));
    s.until(b, |t| t.session_id.is_some()).await;
    let tell = |from: Uuid, to: Uuid| sibling(&s.mgr, from, "notify_sibling", &serde_json::json!({ "id": to, "text": "mudei a API" }));
    assert!(tell(a, a).is_err() && tell(a, parent.id).is_err() && tell(parent.id, a).is_err());
    tell(a, b).unwrap();
    s.go("pai");
    s.at(parent.id, 1, TaskStatus::Waiting).await;
    s.go("b");
    s.at(parent.id, 2, TaskStatus::Waiting).await;
    let prompts = s.prompts();
    let short = b.simple().to_string()[..8].to_owned();
    assert!(prompts.contains(&format!("(era para a subtarefa {short}, que terminou sem ler) mudei a API")), "{prompts}");
    let refused = tell(a, b).unwrap_err();
    assert!(refused.contains("já terminou"), "{refused}");
    s.go("a");
    s.at(parent.id, 3, TaskStatus::Completed).await;
}
