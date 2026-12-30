//! Falha controlada no primeiro executor. As provas opcionais passam a tarefa de verdade para
//! a CLI indicada, em pasta e banco descartáveis, sem ferramentas do daemon.
use av_core::work::{WorkFields, WorkKind};
use av_core::{AgentKind, Delegation, Limits, Manager, Store, SubmitOptions, TaskSpec, TaskStatus};
use std::{collections::HashMap, time::Duration};
use uuid::Uuid;

enum Fault {
    Network,
    Missing,
    Restricted,
}
async fn scenario(real: Option<AgentKind>, fault: Fault) {
    let missing = matches!(fault, Fault::Missing | Fault::Restricted);
    use AgentKind::*;
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("test.db");
    let project = dir.path().join("project");
    std::fs::create_dir(&project).unwrap();
    std::fs::write(project.join("prova"), "").unwrap();
    let target = real.unwrap_or(Codex);
    let leader = if target == ClaudeCode { Codex } else { ClaudeCode };
    let first = if target == Agy { Omp } else { Agy };
    let seed = Manager::new(Store::open(&db).unwrap()).unwrap();
    let preset = seed
        .create_preset(
            serde_json::from_value(serde_json::json!({
                "name":"Alternativa", "agent":target,"autonomy": "full","isolated":false,
                "effort": (target == Omp).then_some("low")
            }))
            .unwrap(),
        )
        .unwrap();
    let primary = seed
        .create_preset(
            serde_json::from_value(serde_json::json!({
                "name":"Principal","agent":first,"autonomy": "full"
            }))
            .unwrap(),
        )
        .unwrap();
    let restricted = seed
        .create_preset(
            serde_json::from_value(serde_json::json!({
                "name":"Restrito","agent":leader,"autonomy": "full","delegates_to":[primary.id]
            }))
            .unwrap(),
        )
        .unwrap();
    drop(seed);
    let lead = av_fake_cli::sh(
        &dir.path().join("lead"),
        r#"
[ -f prova ] || exit 0
while [ ! -f liberar ]; do sleep 0.02; done
echo '{"type":"thread.started","thread_id":"coord"}'
echo '{"type":"system","subtype":"init","session_id":"coord","model":"fake"}'
echo '{"type":"result","subtype":"success","result":"ok","total_cost_usd":1.0}'"#,
    );
    let failed = if missing {
        dir.path().join("ausente")
    } else {
        av_fake_cli::sh(
            &dir.path().join("fail"),
            r#"
[ -f prova ] || exit 0
echo tentativa >> tentativas
echo 'connect ECONNREFUSED' >&2
exit 1"#,
        )
    };
    let alternative = if real.is_some() {
        target.binary().into()
    } else {
        av_fake_cli::sh(
            &dir.path().join("ok"),
            r#"echo '{"type":"thread.started","thread_id":"alternativa"}'
echo '{"type":"item.completed","item":{"type":"agent_message","text":"AV_OK"}}'"#,
        )
    };
    let mgr = Manager::with_limits(
        Store::open(&db).unwrap(),
        HashMap::from([(leader, lead), (first, failed), (target, alternative)]),
        Limits {
            work_retries: 4,
            retry_delay_secs: 0,
            work_timeout_secs: Some(150),
            work_fallback_preset: Some(preset.id),
            ..Default::default()
        },
    )
    .unwrap();
    let p = mgr.add_project(project.to_str().unwrap(), None).unwrap().id;
    let create = |kind, title: &str, parent_id| {
        mgr.create_work_item(
            p,
            kind,
            WorkFields {
                title: title.into(),
                parent_id,
                ..Default::default()
            },
        )
        .unwrap()
        .id
    };
    let feature = create(WorkKind::Feature, "Supervisão", None);
    let item = create(WorkKind::Task, "Verificação de disponibilidade", Some(feature));
    let mut spec: TaskSpec = serde_json::from_value(serde_json::json!({
        "agent":leader,"cwd":project,"prompt":"Coordenar","autonomy": "full"
    }))
    .unwrap();
    if matches!(fault, Fault::Restricted) {
        spec.preset_id = Some(restricted.id);
    }
    let parent = mgr
        .submit_with(
            spec,
            SubmitOptions {
                work_id: Some(feature),
                ..Default::default()
            },
        )
        .unwrap()
        .0
        .id;
    let wait = |id: Uuid, running: bool| {
        let mgr = mgr.clone();
        async move {
            tokio::time::timeout(Duration::from_secs(180), async {
                loop {
                    let task = mgr.get_task(id).unwrap();
                    if if running {
                        task.status == TaskStatus::Running
                    } else {
                        task.status.is_settled() || task.status == TaskStatus::Blocked
                    } {
                        break task;
                    }
                    tokio::time::sleep(Duration::from_millis(30)).await;
                }
            })
            .await
            .unwrap()
        }
    };
    wait(parent, true).await;
    let request = Delegation {
        preset: None,
        agent: Some(first),
        prompt: "Teste sem MCP. Não use ferramentas nem comandos, não altere arquivos. Responda apenas AV_OK.".into(),
        autonomy: None,
        isolated: Some(false),
        work_item: Some(item),
        model: None,
        effort: None,
        role: None,
        review: None,
    };
    if matches!(fault, Fault::Restricted) {
        let request = Delegation {
            preset: Some(primary.id.to_string()),
            ..request
        };
        assert!(
            mgr.delegate(parent, request)
                .unwrap_err()
                .to_string()
                .contains("não está instalada")
        );
        assert!(mgr.children(parent).unwrap().is_empty());
        assert!(mgr.work_item(p, item).unwrap().execution_id.is_none());
        mgr.shutdown().await;
        return;
    }
    let child = mgr.delegate(parent, request).unwrap();
    assert_eq!(child.spec.timeout_secs, Some(150));
    wait(child.id, false).await;
    std::fs::write(project.join("liberar"), "").unwrap();
    let end = wait(parent, false).await;
    let children = mgr.children(parent).unwrap();
    let current = mgr.work_item(p, item).unwrap().execution_id.unwrap();
    let done = mgr.get_task(current).unwrap();
    mgr.shutdown().await;
    eprintln!(
        "{target:?} execução inicial={:?}, turnos={}, executor final={:?}, estado={:?}, coordenação={:?}",
        child.spec.agent,
        mgr.get_task(child.id).unwrap().turns,
        done.spec.agent,
        done.status,
        end.status
    );
    if missing {
        assert_eq!(children.len(), 1);
        assert_eq!(child.id, current);
    } else {
        assert_eq!(
            std::fs::read_to_string(project.join("tentativas")).unwrap().lines().count(),
            2
        );
        assert_eq!(children.len(), 2);
        assert_eq!(done.retry_of, Some(child.id));
    }
    assert_eq!(done.spec.preset_id, Some(preset.id));
    assert_eq!(done.status, TaskStatus::Completed);
    assert_eq!(done.turns, 1);
    assert!(done.session_id.is_some());
    assert_eq!(end.turns, 2);
    assert!(end.status.succeeded());
}

#[tokio::test]
async fn erro_repetido_para_e_redistribui_uma_vez() {
    scenario(None, Fault::Network).await
}
#[tokio::test]
async fn cli_ausente_usa_alternativa_antes_de_criar_a_tarefa() {
    scenario(None, Fault::Missing).await
}
#[tokio::test]
async fn cli_ausente_nao_fura_lista_de_presets_da_coordenadora() {
    scenario(None, Fault::Restricted).await
}

#[tokio::test]
#[ignore = "usa a conta da CLI e pode gerar custo"]
async fn redistribui_para_claude() {
    scenario(Some(AgentKind::ClaudeCode), Fault::Network).await
}
#[tokio::test]
#[ignore = "usa a conta da CLI e pode gerar custo"]
async fn redistribui_para_codex() {
    scenario(Some(AgentKind::Codex), Fault::Network).await
}
#[tokio::test]
#[ignore = "usa a conta da CLI e pode gerar custo"]
async fn redistribui_para_omp() {
    scenario(Some(AgentKind::Omp), Fault::Network).await
}
#[tokio::test]
#[ignore = "usa a conta da CLI e pode gerar custo"]
async fn redistribui_para_agy() {
    scenario(Some(AgentKind::Agy), Fault::Network).await
}

mod scene;
use scene::{Scene, delegation};

async fn plan(s: &Scene) -> (Uuid, Uuid, Uuid) {
    let project = s.mgr.add_project(&s.spec("x").cwd, None).unwrap().id;
    let new = |kind, title: &str, parent_id| {
        s.mgr
            .create_work_item(
                project,
                kind,
                WorkFields {
                    title: title.into(),
                    parent_id,
                    ..Default::default()
                },
            )
            .unwrap()
            .id
    };
    let feature = new(WorkKind::Feature, "Coordenação", None);
    let item = new(WorkKind::Task, "Execução", Some(feature));
    let parent = s
        .mgr
        .submit_with(
            s.spec("pai"),
            SubmitOptions {
                work_id: Some(feature),
                ..Default::default()
            },
        )
        .unwrap()
        .0
        .id;
    s.opened(parent).await;
    (project, parent, item)
}

#[tokio::test]
async fn respostas_nao_gastam_correcoes_e_nova_delegacao_nao_reinicia_a_conta() {
    let s = Scene::with(Limits {
        work_corrections: 1,
        ..Default::default()
    });
    let (_, parent, item) = plan(&s).await;
    let request = Delegation {
        work_item: Some(item),
        ..delegation("filha")
    };
    s.mark("pergunta-filha");
    s.go("filha");
    let id = s.mgr.delegate(parent, request.clone()).unwrap().id;
    let child = s.at(id, 1, TaskStatus::Completed).await;
    assert!(child.asking);
    s.go("resposta");
    s.mgr.send_to_child(parent, &child, "resposta".into()).unwrap();
    let child = s.at(id, 2, TaskStatus::Completed).await;
    s.go("ajuste");
    s.mgr.send_to_child(parent, &child, "ajuste".into()).unwrap();
    let child = s.at(id, 3, TaskStatus::Completed).await;
    assert!(
        s.mgr
            .send_to_child(parent, &child, "novo".into())
            .unwrap_err()
            .to_string()
            .contains("limite de correções")
    );
    assert!(
        s.mgr
            .delegate(parent, request)
            .unwrap_err()
            .to_string()
            .contains("limite de correções")
    );
    assert_eq!(s.mgr.children(parent).unwrap().len(), 1);
    s.go("pai");
    s.at(parent, 2, TaskStatus::Completed).await;
}

#[tokio::test]
async fn reinicio_com_filha_interrompida_respeita_pausa_e_recupera_uma_vez() {
    let limits = Limits {
        retry_delay_secs: 0,
        ..Default::default()
    };
    let s = Scene::with(limits);
    let (project, parent, item) = plan(&s).await;
    let child = s
        .mgr
        .delegate(
            parent,
            Delegation {
                work_item: Some(item),
                ..delegation("filha")
            },
        )
        .unwrap();
    s.opened(child.id).await;
    s.go("pai");
    s.at(parent, 1, TaskStatus::Waiting).await;
    s.mgr.set_project_paused(project, true).unwrap();
    s.mgr.shutdown().await;
    drop(s.mgr);
    let s = Scene {
        mgr: Scene::reopen(&s.dir, limits).await,
        dir: s.dir,
    };
    s.mgr.resume_deliveries();
    assert_eq!(s.mgr.get_task(child.id).unwrap().turns, 1);
    s.go("Recuperação");
    s.mgr.set_project_paused(project, false).unwrap();
    s.mgr.resume_deliveries();
    s.at(child.id, 2, TaskStatus::Completed).await;
    s.at(parent, 2, TaskStatus::Completed).await;
    assert_eq!(s.mgr.children(parent).unwrap().len(), 1);
    assert_eq!(s.prompts().matches("Recuperação automática").count(), 1);
}

#[tokio::test]
async fn duas_perguntas_chegam_juntas_sem_repetir_as_filhas() {
    let s = Scene::new();
    let (project, parent, first) = plan(&s).await;
    let second = s
        .mgr
        .create_work_item(
            project,
            WorkKind::Task,
            WorkFields {
                title: "Outra tarefa".into(),
                parent_id: s.mgr.work_item(project, first).unwrap().fields.parent_id,
                ..Default::default()
            },
        )
        .unwrap()
        .id;
    for (item, name) in [(first, "api"), (second, "web")] {
        s.mark(&format!("pergunta-{name}"));
        s.go(name);
        let child = s
            .mgr
            .delegate(
                parent,
                Delegation {
                    work_item: Some(item),
                    ..delegation(name)
                },
            )
            .unwrap();
        assert!(s.at(child.id, 1, TaskStatus::Completed).await.asking);
    }
    s.go("pai");
    s.at(parent, 2, TaskStatus::Completed).await;
    assert_eq!(s.delivered(parent).len(), 1);
    assert_eq!(s.delivered(parent)[0].len(), 2);
    assert!(s.prompts().contains("Agrupe as demais"));
    assert!(s.mgr.children(parent).unwrap().iter().all(|t| t.turns == 1));
}

#[tokio::test]
async fn painel_rejeita_outra_janela_apos_edicao_e_preserva_pausa(){
    use serde_json::json;
    let s=Scene::new();
    let (project,parent,item)=plan(&s).await;
    let m=&s.mgr;
    let version=|state:&serde_json::Value|state["version"].as_str().unwrap().to_owned();
    let view=m.plan_state(parent).unwrap();
    let paused=m.plan_command(parent,&version(&view),"pause",json!(null)).unwrap();
    assert_eq!(paused["next"],"paused");
    let work=m.work_item(project,item).unwrap();
    m.update_work_item(project,item,WorkFields{title:"Nova entrega".into(),..work.fields}).unwrap();
    assert!(m.plan_command(parent,&version(&paused),"resume",json!(null)).is_err());
    let req=Delegation{work_item:Some(item),..delegation("filha")};
    assert!(m.delegate(parent,req.clone()).is_err());
    let updated=m.plan_state(parent).unwrap();
    assert_eq!(updated["items"][0]["title"],"Nova entrega");
    assert_eq!(updated["next"],"paused");
    let resumed=m.plan_command(parent,&version(&updated),"resume",json!(null)).unwrap();
    assert!(m.plan_command(parent,&version(&resumed),"budget",json!(1)).is_err());
    assert!(m.plan_command(parent,&version(&resumed),"check",json!("sh")).is_err());
    s.go("filha");
    let child=m.delegate(parent,req).unwrap();
    s.at(child.id,1,TaskStatus::Completed).await;
    let view=m.plan_state(parent).unwrap();
    let cancelled=m.plan_command(parent,&version(&view),"cancel",json!(null)).unwrap();
    assert_eq!(cancelled["next"],"cancelled");
    assert!(m.plan_command(parent,&version(&cancelled),"resume",json!(null)).is_err());
    assert_eq!(cancelled["history"].as_array().unwrap().len(),3);
}

#[tokio::test]
async fn redirecionamento_recusado_nao_altera_historico_nem_versao() {
    use serde_json::json;
    let s = Scene::new();
    let (_, parent, _) = plan(&s).await;
    let m = &s.mgr;
    for i in 0..av_core::manager::MAX_QUEUE {
        m.queue_message(parent, format!("pendente {i}"), vec![]).unwrap();
    }
    let before = m.plan_state(parent).unwrap();
    let version = before["version"].as_str().unwrap();
    assert!(m.plan_command(parent, version, "redirect", json!("mensagem recusada")).is_err());
    let after = m.plan_state(parent).unwrap();
    assert_eq!(before["history"], after["history"]);
    assert_eq!(before["version"], after["version"]);
    m.shutdown().await;
}

/// O perfil da pessoa manda no plano dela: quantas rodam juntas e quantas correções. Trocá-lo vale na hora, sem esperar a fila andar.
#[tokio::test]
async fn o_perfil_do_plano_limita_as_vagas_e_as_correcoes() {
    let s = Scene::with(Limits::default());
    let (project, parent, first) = plan(&s).await;
    let feature = s.mgr.work_item(project, first).unwrap().fields.parent_id;
    let second = s.mgr.create_work_item(project, WorkKind::Task, WorkFields { title: "Outra".into(), parent_id: feature, ..Default::default() }).unwrap().id;
    let choose = |id: &str| {
        let state = s.mgr.plan_state(parent).unwrap();
        s.mgr.plan_command(parent, state["version"].as_str().unwrap(), "profile", serde_json::json!(id)).unwrap();
    };
    let input = serde_json::json!({ "name": "Um por vez", "max_parallel": 1, "corrections": 0 });
    let mine = s.mgr.save_orchestration_profile(serde_json::from_value(input).unwrap()).unwrap();
    choose(&mine.id);
    let open = |item, name: &str| s.mgr.delegate(parent, Delegation { work_item: Some(item), ..delegation(name) }).unwrap().id;
    let one = open(first, "filha");
    s.opened(one).await;
    let two = open(second, "outra");
    s.until(two, |t| t.waiting.is_some()).await;
    assert_eq!(s.mgr.queue_position(&s.mgr.get_task(two).unwrap()), Some(1), "só uma vaga");
    choose("standard");
    s.opened(two).await;
    choose(&mine.id);
    s.go("filha");
    let child = s.at(one, 1, TaskStatus::Completed).await;
    let refused = s.mgr.send_to_child(parent, &child, "ajuste".into()).unwrap_err().to_string();
    assert!(refused.contains("limite de correções"), "{refused}");
    s.go("outra");
    s.at(two, 1, TaskStatus::Completed).await;
    s.go("pai");
}
