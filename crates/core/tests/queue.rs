//! Fila de subtarefas (ADR 0023): vagas, ordem, o que se confere ao abrir e o reinício.

mod scene;

use std::time::Duration;

use av_core::manager::{Limits, Manager};
use av_core::model::WaitReason;
use av_core::{Delegation, DeliveryState, Store, TaskStatus};
use scene::{Scene, delegation};
use uuid::Uuid;

fn limit(n: usize) -> Limits {
    Limits { max_active: n, ..Limits::default() }
}

fn status(mgr: &Manager, id: Uuid) -> TaskStatus {
    mgr.get_task(id).unwrap().status
}

async fn in_queue(s: &Scene, id: Uuid) {
    s.until(id, |t| t.status == TaskStatus::Queued && t.waiting == Some(WaitReason::Subtask)).await;
}

async fn running(s: &Scene, id: Uuid) {
    s.until(id, |t| t.status == TaskStatus::Running).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn dez_com_limite_quatro_abrem_em_ordem_e_chegam_todas() {
    let s = Scene::with(limit(4));
    let parent = s.submit("pai").await;
    let ids: Vec<Uuid> = (0..10).map(|i| s.delegate(parent.id, &format!("t{i}"))).collect();
    for id in &ids[..4] {
        running(&s, *id).await;
    }
    for id in &ids[4..] {
        in_queue(&s, *id).await;
    }
    assert_eq!(s.mgr.queue_position(&s.mgr.get_task(ids[6]).unwrap()), Some(3));
    s.go("pai");
    s.at(parent.id, 1, TaskStatus::Waiting).await;
    for i in 0..10 {
        let open = ids.iter().filter(|id| status(&s.mgr, **id) == TaskStatus::Running).count();
        assert!(open <= 4, "{open} abertas");
        s.go(&format!("t{i}"));
        s.until(ids[i], |t| t.status == TaskStatus::Completed).await;
        if let Some(next) = ids.get(i + 4) {
            running(&s, *next).await;
        }
    }
    s.until(parent.id, |t| t.status == TaskStatus::Completed).await;
    let started: Vec<_> = ids.iter().map(|id| s.mgr.get_task(*id).unwrap().started_at.unwrap()).collect();
    assert!(started[4..].windows(2).all(|w| w[0] <= w[1]), "fora de ordem: {started:?}");
    assert!(s.states(parent.id).iter().all(|(_, state)| *state == DeliveryState::Delivered));
    let mut seen = s.delivered(parent.id).concat();
    seen.sort();
    let mut want = ids;
    want.sort();
    assert_eq!(seen, want);
}

#[tokio::test]
async fn resposta_do_delegate_diz_a_posicao_na_fila() {
    use av_core::orchestration::call;
    let s = Scene::with(limit(1));
    let parent = s.submit("pai").await;
    let ask = async |prompt: &str| -> serde_json::Value {
        let args = serde_json::json!({ "agent": "claude", "prompt": prompt, "isolated": false });
        serde_json::from_str(&call(&s.mgr, parent.id, "delegate", &args).await.unwrap()).unwrap()
    };
    assert!(ask("a").await["queue_position"].is_null());
    assert_eq!(ask("b").await["queue_position"], 1);
    assert_eq!(ask("c").await["queue_position"], 2);
    s.mgr.cancel(parent.id).unwrap();
}

#[tokio::test]
async fn send_acima_do_limite_espera_a_vez() {
    use av_core::orchestration::call;
    let s = Scene::with(limit(1));
    let parent = s.submit("pai").await;
    let a = s.delegate(parent.id, "a");
    s.go("a");
    s.until(a, |t| t.status == TaskStatus::Completed).await;
    let b = s.delegate(parent.id, "b");
    running(&s, b).await;
    let args = serde_json::json!({ "id": a, "message": "ajuste" });
    let sent: serde_json::Value = serde_json::from_str(&call(&s.mgr, parent.id, "send", &args).await.unwrap()).unwrap();
    assert_eq!(sent["queue_position"], 1);
    in_queue(&s, a).await;
    s.go("b");
    running(&s, a).await;
    s.go("ajuste");
    s.at(a, 2, TaskStatus::Completed).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn netas_rodam_com_as_quatro_vagas_de_quem_espera_por_elas() {
    use av_core::orchestration::call;
    let s = Scene::with(limit(4));
    let parent = s.submit("pai").await;
    let children: Vec<Uuid> = (0..4).map(|_| s.delegate(parent.id, "filha")).collect();
    let mut waits = Vec::new();
    for child in &children {
        running(&s, *child).await;
    }
    for child in &children {
        let grand = s.delegate(*child, "neta");
        in_queue(&s, grand).await;
        let (mgr, child) = (s.mgr.clone(), *child);
        waits.push(tokio::spawn(async move {
            call(&mgr, child, "wait", &serde_json::json!({ "timeout_seconds": 10 })).await.unwrap()
        }));
    }
    for child in &children {
        let grand = s.mgr.children(*child).unwrap()[0].id;
        running(&s, grand).await;
    }
    s.go("neta");
    for wait in waits {
        let out: serde_json::Value = serde_json::from_str(&wait.await.unwrap()).unwrap();
        assert_eq!(out["done"], true);
    }
    s.go("filha");
    s.go("pai");
    s.until(parent.id, |t| t.status == TaskStatus::Completed).await;
}

/// Muda os limites como a rota do app faz.
fn change(s: &Scene, value: serde_json::Value) {
    s.mgr.set_subtask_limits(serde_json::from_value(value).unwrap()).unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn aumentar_o_limite_abre_na_hora_as_que_esperam_ate_o_novo_teto() {
    let s = Scene::with(limit(1));
    let parent = s.submit("pai").await;
    let ids: Vec<Uuid> = (0..5).map(|i| s.delegate(parent.id, &format!("t{i}"))).collect();
    running(&s, ids[0]).await;
    for id in &ids[1..] {
        in_queue(&s, *id).await;
    }
    // Nenhuma termina: só a mudança do limite as acorda.
    change(&s, serde_json::json!({ "max_active": 3 }));
    for id in &ids[1..3] {
        running(&s, *id).await;
    }
    s.quiet().await;
    for id in &ids[3..] {
        assert_eq!(status(&s.mgr, *id), TaskStatus::Queued);
    }
    assert_eq!(s.mgr.queue_position(&s.mgr.get_task(ids[3]).unwrap()), Some(1));
    s.mgr.cancel(parent.id).unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn diminuir_o_limite_nao_interrompe_ninguem_e_segura_as_novas() {
    let s = Scene::with(limit(3));
    let parent = s.submit("pai").await;
    let ids: Vec<Uuid> = (0..4).map(|i| s.delegate(parent.id, &format!("t{i}"))).collect();
    for id in &ids[..3] {
        running(&s, *id).await;
    }
    in_queue(&s, ids[3]).await;
    change(&s, serde_json::json!({ "max_active": 1 }));
    s.quiet().await;
    assert!(ids[..3].iter().all(|id| status(&s.mgr, *id) == TaskStatus::Running));
    // Com duas a menos ainda há uma rodando: a vaga só aparece quando a última acaba.
    for (i, id) in ids[..2].iter().enumerate() {
        s.go(&format!("t{i}"));
        s.until(*id, |t| t.status == TaskStatus::Completed).await;
    }
    s.quiet().await;
    assert_eq!(status(&s.mgr, ids[2]), TaskStatus::Running);
    assert_eq!(status(&s.mgr, ids[3]), TaskStatus::Queued);
    s.go("t2");
    running(&s, ids[3]).await;
    s.mgr.cancel(parent.id).unwrap();
}

#[tokio::test]
async fn niveis_e_total_por_arvore_valem_na_proxima_delegacao() {
    let s = Scene::with(limit(4));
    let parent = s.submit("pai").await;
    let child = s.delegate(parent.id, "a");
    running(&s, child).await;
    let can = |id| s.mgr.can_delegate(&s.mgr.get_task(id).unwrap());
    assert!(can(child));
    change(&s, serde_json::json!({ "max_depth": 1 }));
    assert!(!can(child));
    let refused = s.mgr.delegate(child, delegation("neta")).unwrap_err().to_string();
    assert!(refused.contains("limite de 1 níveis"), "{refused}");
    change(&s, serde_json::json!({ "max_depth": 2, "max_tree_tasks": 2 }));
    assert!(can(child));
    s.delegate(child, "neta");
    let refused = s.mgr.delegate(parent.id, delegation("b")).unwrap_err().to_string();
    assert!(refused.contains("limite 2"), "{refused}");
    change(&s, serde_json::json!({ "max_tree_tasks": null }));
    s.delegate(parent.id, "b");
    s.mgr.cancel(parent.id).unwrap();
}

/// Uma filha rodando com a única vaga, e outra na fila atrás dela.
async fn crowded(s: &Scene) -> (Uuid, Uuid, Uuid) {
    let parent = s.submit("pai").await.id;
    let a = s.delegate(parent, "a");
    running(s, a).await;
    let grand = s.delegate(a, "neta");
    in_queue(s, grand).await;
    (parent, a, grand)
}

#[tokio::test(flavor = "multi_thread")]
async fn cada_saida_do_wait_volta_a_ocupar_a_vaga() {
    use av_core::orchestration::call;
    let timeout = |secs: f64| serde_json::json!({ "timeout_seconds": secs });
    for exit in ["tempo", "cliente caiu", "terminou"] {
        let s = Scene::with(limit(1));
        let (parent, a, grand) = crowded(&s).await;
        let (mgr, secs) = (s.mgr.clone(), if exit == "tempo" { 1.0 } else { 30.0 });
        let wait = tokio::spawn(async move { call(&mgr, a, "wait", &timeout(secs)).await });
        running(&s, grand).await;
        match exit {
            "tempo" => {
                let out: serde_json::Value = serde_json::from_str(&wait.await.unwrap().unwrap()).unwrap();
                assert_eq!(out["done"], false);
            }
            "cliente caiu" => {
                wait.abort();
                assert!(wait.await.unwrap_err().is_cancelled());
            }
            _ => {
                s.go("neta");
                let out: serde_json::Value = serde_json::from_str(&wait.await.unwrap().unwrap()).unwrap();
                assert_eq!(out["done"], true);
            }
        }
        // A vaga voltou a contar: a próxima espera na fila até alguém terminar.
        let late = s.delegate(parent, "atrasada");
        in_queue(&s, late).await;
        s.quiet().await;
        assert_eq!(status(&s.mgr, late), TaskStatus::Queued, "{exit}");
        s.go("neta");
        s.until(grand, |t| t.status == TaskStatus::Completed).await;
        s.quiet().await;
        assert_eq!(status(&s.mgr, late), TaskStatus::Queued, "{exit}: quem esperava segue rodando");
        s.mgr.cancel(a).unwrap();
        running(&s, late).await;
        s.mgr.cancel(parent).unwrap();
    }
    // Um erro na chamada não mexe na vaga.
    let s = Scene::with(limit(1));
    let (_, a, grand) = crowded(&s).await;
    assert!(call(&s.mgr, a, "wait", &serde_json::json!({ "ids": ["nao-existe"] })).await.is_err());
    s.quiet().await;
    assert_eq!(status(&s.mgr, grand), TaskStatus::Queued);
}

#[tokio::test]
async fn quem_encerra_o_turno_em_waiting_nao_ocupa_vaga() {
    let s = Scene::with(limit(1));
    let (_, a, grand) = crowded(&s).await;
    s.go("a");
    s.at(a, 1, TaskStatus::Waiting).await;
    running(&s, grand).await;
}

#[tokio::test]
async fn entrega_nao_disputa_a_vaga_das_subtarefas() {
    let s = Scene::with(limit(1));
    let (parent, a, grand) = crowded(&s).await;
    s.go("a");
    running(&s, grand).await;
    let other = s.delegate(parent, "outra");
    in_queue(&s, other).await;
    s.go("neta");
    // A neta termina: a vaga vai para a próxima, e a filha acorda mesmo assim.
    running(&s, other).await;
    s.at(a, 2, TaskStatus::Completed).await;
    assert_eq!(status(&s.mgr, other), TaskStatus::Running);
}

fn commit(s: &Scene, file: &str) -> String {
    let repo = git2::Repository::open(s.dir.path().join("cwd")).unwrap();
    std::fs::write(s.dir.path().join("cwd").join(file), file).unwrap();
    let mut index = repo.index().unwrap();
    index.add_path(std::path::Path::new(file)).unwrap();
    index.write().unwrap();
    let sig = git2::Signature::now("t", "t@t").unwrap();
    let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
    let head = repo.head().unwrap().peel_to_commit().unwrap();
    repo.commit(Some("HEAD"), &sig, &sig, file, &tree, &[&head]).unwrap().to_string()
}

#[tokio::test]
async fn worktree_parte_do_commit_de_quando_abre() {
    let s = Scene::with(limit(1));
    s.git();
    let parent = s.submit("pai").await;
    let a = s.delegate(parent.id, "a");
    running(&s, a).await;
    let b = s.mgr.delegate(parent.id, Delegation { isolated: Some(true), ..delegation("b") }).unwrap();
    assert!(b.worktree.is_none(), "na fila não há worktree");
    in_queue(&s, b.id).await;
    let later = commit(&s, "depois.txt");
    s.go("a");
    let b = s.until(b.id, |t| t.status == TaskStatus::Running).await;
    let wt = b.worktree.unwrap();
    assert_eq!(wt.base, later);
    assert!(std::path::Path::new(&wt.dir).join("depois.txt").exists());
    s.go("b");
    s.until(b.id, |t| t.status == TaskStatus::Review).await;
    s.mgr.discard_worktree(b.id).await.unwrap();
}

#[tokio::test]
async fn erro_ao_criar_a_worktree_vira_falha_entregue() {
    let s = Scene::with(limit(1));
    s.git();
    let parent = s.submit("pai").await;
    let a = s.delegate(parent.id, "a");
    running(&s, a).await;
    let b = s.mgr.delegate(parent.id, Delegation { isolated: Some(true), ..delegation("b") }).unwrap();
    std::fs::rename(s.dir.path().join("cwd/.git"), s.dir.path().join("git-fora")).unwrap();
    s.go("a");
    let b = s.until(b.id, |t| t.status == TaskStatus::Failed).await;
    assert!(b.summary.as_deref().is_some_and(|m| m.contains("worktree")), "{:?}", b.summary);
    s.go("pai");
    s.until(parent.id, |t| t.status == TaskStatus::Completed).await;
    // Fora de um repositório, o envio já decide que não é isolada.
    let parent = s.submit("pai2").await;
    let c = s.mgr.delegate(parent.id, Delegation { isolated: None, ..delegation("c") }).unwrap();
    assert!(!c.spec.isolated);
}

#[tokio::test]
async fn revisao_na_fila_reconfere_a_revisada_ao_abrir() {
    let s = Scene::with(limit(1));
    s.git();
    let parent = s.submit("pai").await;
    let a = s.mgr.delegate(parent.id, Delegation { isolated: Some(true), ..delegation("a") }).unwrap().id;
    s.go("a");
    s.until(a, |t| t.status == TaskStatus::Review).await;
    let b = s.delegate(parent.id, "b");
    running(&s, b).await;
    let review = s.mgr.delegate(parent.id, Delegation { review: Some(a), ..delegation("revise") }).unwrap();
    in_queue(&s, review.id).await;
    // Mesclar e descartar esperam o revisor, também na fila.
    let refused = s.mgr.discard_worktree(a).await.unwrap_err().to_string();
    assert!(refused.contains("um revisor ainda roda nesta worktree"), "{refused}");
    let refused = s.mgr.delete_task(a).unwrap_err().to_string();
    assert!(refused.contains("um revisor ainda roda na worktree"), "{refused}");
    // A revisada volta a trabalhar: a revisão confere de novo ao abrir e falha sem abrir a CLI.
    s.mgr.send_message(a, "de novo".into()).unwrap();
    running(&s, a).await;
    s.go("b");
    let review = s.until(review.id, |t| t.status == TaskStatus::Failed).await;
    assert!(review.summary.as_deref().is_some_and(|m| m.contains("ainda está rodando")), "{:?}", review.summary);
    s.go("de novo");
}

#[tokio::test]
async fn reinicio_devolve_a_fila_na_mesma_ordem() {
    let s = Scene::with(limit(1));
    let parent = s.submit("pai").await;
    let a = s.delegate(parent.id, "a");
    running(&s, a).await;
    let queued: Vec<Uuid> = ["b", "c", "d"].iter().map(|n| s.delegate(parent.id, n)).collect();
    for id in &queued {
        in_queue(&s, *id).await;
    }
    s.mgr.shutdown().await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    // A vaga de quem foi encerrado não abre ninguém durante o desligamento.
    for id in &queued {
        assert_eq!(status(&s.mgr, *id), TaskStatus::Queued);
    }
    let Scene { dir, mgr } = s;
    drop(mgr);
    for _ in 0..200 {
        if Store::open(&dir.path().join("av.db")).is_ok() { break }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let s = Scene { mgr: Scene::open(&dir, limit(1)), dir };
    assert_eq!(status(&s.mgr, a), TaskStatus::Failed);
    assert_eq!(s.mgr.resume_scheduled().unwrap(), 3);
    s.mgr.resume_deliveries();
    running(&s, queued[0]).await;
    in_queue(&s, queued[1]).await;
    in_queue(&s, queued[2]).await;
    s.go("b");
    running(&s, queued[1]).await;
    assert_eq!(status(&s.mgr, queued[2]), TaskStatus::Queued);
    s.go("c");
    running(&s, queued[2]).await;
    s.go("d");
    s.until(queued[2], |t| t.status == TaskStatus::Completed).await;
}

#[tokio::test]
async fn cancelar_e_comecar_agora_com_a_subtarefa_na_fila() {
    let s = Scene::with(limit(1));
    let parent = s.submit("pai").await;
    let a = s.delegate(parent.id, "a");
    running(&s, a).await;
    let ids: Vec<Uuid> = ["b", "c", "d"].iter().map(|n| s.delegate(parent.id, n)).collect();
    for id in &ids {
        in_queue(&s, *id).await;
    }
    // Na fila ela ainda está ocupada; cancelada, dá para apagar.
    assert!(s.mgr.delete_task(ids[0]).is_err());
    s.mgr.cancel(ids[0]).unwrap();
    let b = s.until(ids[0], |t| t.status == TaskStatus::Cancelled).await;
    assert!(b.started_at.is_none());
    s.mgr.delete_task(ids[0]).unwrap();
    // Fura a fila: abre com a vaga ocupada e passa na frente da anterior.
    s.mgr.start_now(ids[2]).unwrap();
    running(&s, ids[2]).await;
    assert_eq!(status(&s.mgr, ids[1]), TaskStatus::Queued);
    // Pausar o projeto não para as subtarefas.
    let cwd = s.dir.path().join("cwd").canonicalize().unwrap().display().to_string();
    let project = s.mgr.add_project(&cwd, None).unwrap();
    s.mgr.set_project_paused(project.id, true).unwrap();
    s.go("a");
    running(&s, ids[1]).await;
    s.mgr.set_project_paused(project.id, false).unwrap();
    let last = s.delegate(parent.id, "e");
    in_queue(&s, last).await;
    s.mgr.cancel(parent.id).unwrap();
    for id in [parent.id, ids[1], ids[2], last] {
        s.until(id, |t| t.status == TaskStatus::Cancelled).await;
    }
}

#[tokio::test]
async fn teto_total_da_arvore_recusa_com_o_motivo() {
    let s = Scene::with(Limits { max_tree_tasks: 2, ..limit(1) });
    let parent = s.submit("pai").await;
    let a = s.delegate(parent.id, "a");
    s.delegate(parent.id, "b");
    let refused = s.mgr.delegate(parent.id, delegation("c")).unwrap_err().to_string();
    assert!(refused.contains("limite 2") && refused.contains("AV_MAX_TREE_TASKS"), "{refused}");
    // As que já terminaram continuam contando.
    s.go("a");
    s.until(a, |t| t.status == TaskStatus::Completed).await;
    assert!(s.mgr.delegate(parent.id, delegation("c")).is_err());
}

#[tokio::test]
async fn terminal_espera_na_fila_do_projeto_e_o_total_e_por_sessao() {
    use av_core::orchestration::call_from_terminal;
    let s = Scene::with(Limits { max_tree_tasks: 2, ..limit(1) });
    let cwd = s.dir.path().join("cwd").canonicalize().unwrap().display().to_string();
    s.mgr.add_project(&cwd, None).unwrap();
    let caller = |session: &str| s.mgr.terminal_caller(session, "kiro-cli", &cwd).unwrap().unwrap();
    let (one, two) = (caller("sessao-um"), caller("sessao-dois"));
    let ask = async |caller: &av_core::manager::hub::TerminalCaller, prompt: &str| {
        let args = serde_json::json!({ "agent": "claude", "prompt": prompt, "isolated": false });
        let text = call_from_terminal(&s.mgr, caller, "delegate", &args).await?;
        let v: serde_json::Value = serde_json::from_str(&text).unwrap();
        Ok::<_, String>((v["id"].as_str().unwrap().parse::<Uuid>().unwrap(), v["queue_position"].as_u64()))
    };
    let (a, first) = ask(&one, "a").await.unwrap();
    running(&s, a).await;
    let (b, second) = ask(&two, "b").await.unwrap();
    assert_eq!((first, second), (None, Some(1)), "a vaga é do projeto, não da sessão");
    in_queue(&s, b).await;
    let (c, third) = ask(&one, "c").await.unwrap();
    assert_eq!(third, Some(2));
    assert!(ask(&one, "d").await.unwrap_err().contains("nesta sessão"));
    s.go("a");
    running(&s, b).await;
    assert_eq!(status(&s.mgr, c), TaskStatus::Queued);
    // Um `send` do terminal espera a vez do mesmo jeito.
    let args = serde_json::json!({ "id": a, "message": "ajuste" });
    call_from_terminal(&s.mgr, &one, "send", &args).await.unwrap();
    s.go("b");
    running(&s, c).await;
    assert_eq!(status(&s.mgr, a), TaskStatus::Queued);
    s.go("c");
    running(&s, a).await;
}

#[tokio::test]
async fn parar_tudo_alcanca_as_filhas_de_um_pai_que_falhou() {
    use DeliveryState::*;
    let s = Scene::with(limit(1));
    let parent = s.submit("pai").await;
    let done = s.delegate(parent.id, "pronta");
    s.go("pronta");
    s.until(done, |t| t.status == TaskStatus::Completed).await;
    let a = s.delegate(parent.id, "a");
    let b = s.delegate(parent.id, "b");
    running(&s, a).await;
    in_queue(&s, b).await;
    s.mark("falha-pai");
    s.go("pai");
    s.at(parent.id, 1, TaskStatus::Failed).await;
    s.until(done, |_| s.states(parent.id)[0].1 == Held).await;
    assert_eq!(s.mgr.cancel_all(None).unwrap(), 1, "uma árvore");
    for id in [a, b] {
        s.until(id, |t| t.status == TaskStatus::Cancelled).await;
    }
    s.quiet().await;
    s.at(parent.id, 1, TaskStatus::Failed).await;
    assert!(s.mgr.get_task(b).unwrap().started_at.is_none(), "a da fila não chegou a abrir");
    // O resultado da que terminou antes continua esperando o pai; as que pararam não voltam.
    assert_eq!(s.states(parent.id), [(done, Held), (a, Dropped), (b, Dropped)]);
    assert_eq!(s.mgr.deliveries(parent.id).unwrap()[1].reason_code, Some(av_core::DeliveryReason::StoppedTogether));
    assert_eq!(s.mgr.cancel_all(None).unwrap(), 0);
    s.go("siga");
    s.mgr.send_message(parent.id, "siga".into()).unwrap();
    s.at(parent.id, 3, TaskStatus::Completed).await;
    assert_eq!(s.delivered(parent.id), [vec![done]]);
}

#[tokio::test]
async fn parar_tudo_de_um_projeto_vale_pela_raiz_e_nao_mexe_em_quem_assentou() {
    let s = Scene::new();
    s.git();
    let cwd = s.dir.path().join("cwd").canonicalize().unwrap().display().to_string();
    let other = s.dir.path().join("outro");
    std::fs::create_dir(&other).unwrap();
    let project = s.mgr.add_project(&cwd, None).unwrap();
    let outside = s.mgr.add_project(&other.display().to_string(), None).unwrap();
    let loose = s.submit_spec(av_core::TaskSpec { cwd: outside.path.clone(), ..s.spec("solta") }).await;

    // O pai termina em revisão e o usuário volta a falar com a filha, que roda na worktree dele.
    let parent = s.submit_spec(av_core::TaskSpec { cwd: cwd.clone(), isolated: true, ..s.spec("pai") }).await;
    let child = s.delegate(parent.id, "a");
    s.go("a");
    s.until(child, |t| t.status == TaskStatus::Completed).await;
    s.go("pai");
    s.at(parent.id, 2, TaskStatus::Review).await;
    s.mgr.send_message(child, "mais".into()).unwrap();
    s.at(child, 2, TaskStatus::Running).await;
    let dir = s.mgr.get_task(child).unwrap().spec.cwd;
    assert!(dir != cwd && !dir.starts_with(&format!("{cwd}/")), "{dir}");

    assert_eq!(s.mgr.cancel_all(Some(project.id)).unwrap(), 1);
    s.at(child, 2, TaskStatus::Cancelled).await;
    s.quiet().await;
    s.at(parent.id, 2, TaskStatus::Review).await;
    assert_eq!(status(&s.mgr, loose.id), TaskStatus::Running);
    assert_eq!(s.mgr.cancel_all(Some(project.id)).unwrap(), 0);
    assert_eq!(s.mgr.cancel_all(Some(outside.id)).unwrap(), 1);
    s.until(loose.id, |t| t.status == TaskStatus::Cancelled).await;
}

#[tokio::test]
async fn parar_tudo_conta_cada_arvore_uma_vez_e_nada_acorda() {
    let s = Scene::with(limit(1));
    let (one, two) = (s.submit("pai").await, s.submit("outra").await);
    let a = s.delegate(one.id, "a");
    running(&s, a).await;
    let b = s.delegate(one.id, "b");
    s.go("pai");
    s.at(one.id, 1, TaskStatus::Waiting).await;
    assert_eq!(s.mgr.cancel_all(None).unwrap(), 2);
    for id in [one.id, two.id, a, b] {
        s.until(id, |t| t.status == TaskStatus::Cancelled).await;
    }
    s.quiet().await;
    s.at(one.id, 1, TaskStatus::Cancelled).await;
    assert!(s.delivered(one.id).is_empty());
    assert!(s.states(one.id).iter().all(|(_, state)| *state == DeliveryState::Dropped));
}

/// O que o usuário pediu e a CLI não chegou a receber fica na conversa: sem isso o pedido sumia da tela e
/// «Repetir a última mensagem» mandava a anterior.
#[tokio::test]
async fn mensagem_cancelada_antes_de_a_cli_abrir_fica_na_conversa() {
    let s = Scene::new();
    let project = s.mgr.add_project(s.dir.path().join("cwd").to_str().unwrap(), None).unwrap();
    s.mgr.set_project_paused(project.id, true).unwrap();
    let held = async |id| {
        s.until(id, |t| t.waiting == Some(WaitReason::Paused)).await;
        s.mgr.cancel(id).unwrap();
        s.until(id, |t| t.status == TaskStatus::Cancelled).await;
    };
    let task = s.mgr.submit(s.spec("primeira")).unwrap();
    held(task.id).await;
    let bot = av_core::MessageAuthor { kind: av_core::AuthorKind::Bot, task: task.id, name: "Cuida do CI".into(), approved: true };
    let options = av_core::MessageOptions { author: Some(bot.clone()), ..Default::default() };
    s.mgr.send_message_with(task.id, "segunda".into(), options).unwrap();
    held(task.id).await;
    let said: Vec<(String, Option<av_core::MessageAuthor>)> = s
        .mgr
        .events(task.id, None)
        .unwrap()
        .into_iter()
        .filter_map(|e| match e.kind {
            av_core::EventKind::UserMessage { text, author, .. } => Some((text, author)),
            _ => None,
        })
        .collect();
    // Quem a escreveu continua escrito junto, como na mensagem que chega à CLI.
    assert_eq!(said, [("primeira".to_owned(), None), ("segunda".to_owned(), Some(bot))]);
    assert!(s.prompts().is_empty(), "nada chegou à CLI");
}
