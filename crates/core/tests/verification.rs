//! Plano em repositório descartável. Só as provas ignoradas usam o revisor real.
mod scene;
use av_core::{
    AgentKind, Delegation, Limits, Manager, Store, SubmitOptions, TaskSpec, TaskStatus,
    work::{WorkAcceptor, WorkAction, WorkFields, WorkKind, WorkStatus},
};
use scene::{Scene, delegation};
use serde_json::json;
use std::{collections::HashMap, path::Path, time::Duration};
use uuid::Uuid;

async fn scenario(real: Option<AgentKind>, late: bool) {
    let dir = tempfile::tempdir().unwrap();
    let cwd = dir.path().join("cwd");
    std::fs::create_dir(&cwd).unwrap();
    let repo = git2::Repository::init(&cwd).unwrap();
    std::fs::write(cwd.join("test_pair.py"),"import unittest, pathlib\nclass Pair(unittest.TestCase):\n def test_pair(self):\n  files = [pathlib.Path(x) for x in ('one', 'two')]\n  self.assertLessEqual(len({p.read_text() for p in files if p.exists()}),1)\n").unwrap();
    let mut index = repo.index().unwrap();
    index.add_path(Path::new("test_pair.py")).unwrap();
    index.write().unwrap();
    let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
    let sig = git2::Signature::now("Teste", "teste@example.com").unwrap();
    repo.commit(Some("HEAD"), &sig, &sig, "base", &tree, &[]).unwrap();
    let mut bins = HashMap::from([(AgentKind::ClaudeCode, Scene::write_cli(&dir))]);
    let reviewer = real.unwrap_or(AgentKind::Codex);
    let fake = av_fake_cli::sh(
        &dir.path().join("review"),
        r#"echo '{"type":"thread.started","thread_id":"review"}'
echo '{"type":"item.completed","item":{"type":"agent_message","text":"AV_APPROVED"}}'
echo '{"type":"turn.completed","usage":{"input_tokens":10,"output_tokens":5}}'"#,
    );
    if real.is_none() {
        bins.insert(reviewer, fake);
    }
    if reviewer == AgentKind::ClaudeCode {
        bins.insert(
            AgentKind::Codex,
            av_fake_cli::sh(
                &dir.path().join("coord"),
                &format!(
                    r#"echo '{{"type":"thread.started","thread_id":"coord"}}'
while [ ! -f one ] && [ ! -f "{}/go-pai" ]; do sleep 0.02; done"#,
                    av_fake_cli::sh_path(dir.path())
                ),
            ),
        );
        bins.remove(&AgentKind::ClaudeCode);
    }
    let mgr = Manager::with_limits(Store::open(&dir.path().join("test.db")).unwrap(), bins, Limits::default()).unwrap();
    let s = Scene { mgr, dir };
    let m = &s.mgr;
    s.go("aviso");
    let project = m.add_project(cwd.to_str().unwrap(), None).unwrap().id;
    let create = |kind, title: &str, parent_id, review_required| {
        m.create_work_item(
            project,
            kind,
            WorkFields {
                title: title.into(),
                criteria: vec!["conteúdo esperado".into()],
                parent_id,
                review_required,
                // Exigir integração não é exigir aceite humano: o merge da coordenadora cumpre.
                integration_required: title == "Primeira" || (title == "Segunda" && !late),
                ..Default::default()
            },
        )
        .unwrap()
        .id
    };
    let feature = create(WorkKind::Feature, "Par", None, false);
    let first = create(WorkKind::Task, "Primeira", Some(feature), true);
    let second = create(WorkKind::Task, "Segunda", Some(feature), false);
    let agent = if reviewer == AgentKind::ClaudeCode {
        AgentKind::Codex
    } else {
        AgentKind::ClaudeCode
    };
    let lead = m
        .submit_with(
            TaskSpec {
                agent,
                isolated: true,
                ..s.spec("pai")
            },
            SubmitOptions {
                work_id: Some(feature),
                ..Default::default()
            },
        )
        .unwrap()
        .0
        .id;
    s.opened(lead).await;
    let change = |action: &str, value: serde_json::Value| {
        m.plan_command(lead, m.plan_state(lead).unwrap()["version"].as_str().unwrap(), action, value)
    };
    if !late {
        change("check", json!("python")).unwrap();
    }
    let token = m.issue_task_token_for_tests(lead);
    let assign = |item: Uuid, name: &str| {
        m.delegate(
            lead,
            Delegation {
                agent: Some(agent),
                work_item: Some(item),
                isolated: Some(true),
                ..delegation(&format!("{name} faça"))
            },
        )
        .unwrap()
        .id
    };
    let a = assign(first, "one");
    let submit = |id: Uuid, name: &'static str, content: &'static str| {
        let s = &s;
        async move {
            s.opened(id).await;
            let child = m.get_task(id).unwrap();
            std::fs::write(Path::new(child.run_dir()).join(name), content).unwrap();
            let key = m.issue_task_token_for_tests(id);
            m.report_work(id, &key, None, Some(vec!["arquivo conferido".into()])).unwrap();
            s.go(name);

            s.until(id, |t| t.status.is_settled()).await
        }
    };
    let child = submit(a, "one", "A").await;
    assert_eq!(m.plan_state(lead).unwrap()["stages"][first.to_string()], "delivered");
    assert!(m.transition_work_item(project, first, WorkAction::Accept, true).is_err());
    assert_eq!(m.work_item(project, first).unwrap().blocked, Some(av_core::work::WorkBlock::PendingMerge));
    // A suíte do plano é opcional (ADR 0046); a revisão que a tarefa exige, não.
    let unreviewed = m.merge_worktree(a).await.unwrap_err().to_string();
    assert!(unreviewed.contains("delegate(review)"), "{unreviewed}");
    let review=m.delegate(lead,Delegation{agent:Some(reviewer),review:Some(a),effort:(reviewer==AgentKind::Omp).then_some("low".into()),..delegation("Revise sem usar ferramentas nem comandos. A única mudança esperada é criar o arquivo one com A. Se não houver evidência suficiente diga INCONCLUSIVO.")}).unwrap();
    if real.is_some() {
        let state = m.plan_state(lead).unwrap();
        assert!(
            state["tasks"]
                .as_array()
                .unwrap()
                .iter()
                .any(|row| row["id"] == json!(review.id))
        );
        assert_eq!(change("pause", json!(null)).unwrap()["next"], "paused");
        assert!(
            m.plan_command(lead, state["version"].as_str().unwrap(), "resume", json!(null))
                .is_err()
        );
        assert_eq!(change("resume", json!(null)).unwrap()["policy"]["paused"], false);
    }
    let end = tokio::time::timeout(Duration::from_secs(150), async {
        loop {
            let t = m.get_task(review.id).unwrap();
            if t.status.is_settled() {
                break t;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(end.spec.autonomy, av_core::Autonomy::Full);
    assert_eq!(end.status, TaskStatus::Completed);
    if real.is_none() {
        assert_eq!(end.summary.as_deref(), Some("AV_APPROVED"));
    }
    let path = Path::new(child.run_dir()).join("one");
    std::fs::write(&path, "B").unwrap();
    assert!(m.merge_worktree(a).await.is_err());
    std::fs::write(&path, "A").unwrap();
    if real.is_some() {
        eprintln!(
            "{reviewer:?}: revisão concluída, pausa e retomada conferidas, comando obsoleto e alteração posterior recusados"
        );
        s.go("pai");
        s.until(lead, |t| t.status.is_settled()).await;
        m.discard_worktree(a).await.unwrap();
        m.discard_worktree(lead).await.unwrap();
        m.shutdown().await;
        return;
    }
    assert_eq!(m.plan_state(lead).unwrap()["stages"][first.to_string()], "integrating");
    m.merge_worktree(a).await.unwrap();
    if late {
        assert_eq!(m.plan_state(lead).unwrap()["decisions"], json!(["decision"]));
    }
    // A tarefa pede a sua revisão: o merge não a aceita sozinho, mas já conta como a integração exigida.
    let waiting = m.work_item(project, first).unwrap();
    assert_eq!((waiting.status, waiting.integrated), (WorkStatus::InReview, true));
    let accepted = m.transition_work_item(project, first, WorkAction::Accept, false).unwrap();
    assert_eq!(accepted.accepted_by, Some(WorkAcceptor::User));
    let refused = m.send_to_child(lead, &m.get_task(a).unwrap(), "refaça".into()).unwrap_err().to_string();
    assert!(refused.contains("o usuário aceitou este item"), "{refused}");
    let b = assign(second, "two");
    submit(b, "two", "B").await;
    assert_eq!(m.work_item(project, second).unwrap().status, WorkStatus::InReview);
    m.merge_worktree(b).await.unwrap();
    let accepted = m.work_item(project, second).unwrap();
    assert_eq!((accepted.status, accepted.accepted_by), (WorkStatus::Accepted, Some(WorkAcceptor::Auto)));
    if late {
        s.go("pai");
        let idle = s.until(lead, |t| t.status.is_settled()).await;
        // Sem suíte autorizada (ADR 0046), o plano com tudo aceito e integrado vai para a revisão do usuário.
        assert_eq!(m.work_item(project, feature).unwrap().status, WorkStatus::InReview);
        assert_eq!(m.plan_state(lead).unwrap()["next"], "accept");
        // Escolher a suíte com o plano pausado e retomar não abre mais um turno: não há o que destravar.
        change("pause", json!(null)).unwrap();
        change("check", json!("python")).unwrap();
        change("resume", json!(null)).unwrap();
        m.resume_deliveries();
        assert_eq!(m.get_task(lead).unwrap().turns, idle.turns);
        m.transition_work_item(project, feature, WorkAction::Accept, false).unwrap();
        m.discard_worktree(lead).await.unwrap();
        return;
    }
    let (failed, ()) = tokio::join!(m.verify_plan(lead, &token), async {
        // A execução é iniciada no mesmo runtime. Observe antes de a suíte encerrar.
        tokio::time::timeout(Duration::from_secs(3), async {
            loop {
                let view = m.plan_state(lead).unwrap();
                if view["verifying"] == true {
                    assert_eq!(view["next"], "verifying");
                    assert!(view["proof"].is_null());
                    break;
                }
                tokio::task::yield_now().await;
            }
        }).await.unwrap();
    });
    let failed = failed.unwrap();
    // A falha aparece no plano, mas não o prende: autorizar e passar a suíte é escolha do usuário (ADR 0046).
    let after = m.plan_state(lead).unwrap();
    assert_eq!((&after["verified"], &after["proof"]["ok"]), (&json!(false), &json!(false)));
    assert_eq!(failed["ok"], false);
    assert!(failed["diagnostics"].as_str().unwrap().contains("AssertionError"));
    assert!(m.transition_work_item(project, feature, WorkAction::Accept, false).is_err());
    s.unmark("go-two");
    let next = m
        .send_to_child(lead, &m.get_task(b).unwrap(), "corrija o par".into())
        .unwrap();
    submit(next.id, "two", "A").await;
    m.merge_worktree(next.id).await.unwrap();
    let state = m.plan_state(lead).unwrap();
    assert_eq!(state["steps"][0]["action"], "correction");
    assert_eq!(state["steps"][0]["item"], json!(second));
    assert_eq!(state["steps"][0]["agent"], json!(next.id));
    // A inspeção final só entrega evidências. Uma alteração local não pode passar por revisão.
    let audit = create(WorkKind::Task, "Inspeção", Some(feature), false);
    let reader = m.delegate(lead, Delegation {
        work_item: Some(audit), isolated: None, autonomy: Some(av_core::Autonomy::ReadOnly),
        ..delegation("auditoria confira")
    }).unwrap().id;
    s.opened(reader).await;
    let reader_token = m.issue_task_token_for_tests(reader);
    let file = Path::new(m.get_task(reader).unwrap().run_dir()).join("extra");
    std::fs::write(&file,"alterado").unwrap();
    let report = || m.report_work(reader, &reader_token, None, Some(vec!["conferido".into()]));
    assert!(report().is_err());
    std::fs::remove_file(file).unwrap();
    report().unwrap();
    s.go("auditoria");
    s.until(reader, |t| t.status.is_settled()).await;
    assert_eq!(m.work_item(project, audit).unwrap().status, WorkStatus::Accepted);
    let ok = m.verify_plan(lead, &token).await.unwrap();
    assert_eq!(ok["ok"], true, "{ok}");
    m.report_work(lead, &token, None, Some(vec!["par testado".into()])).unwrap();
    s.go("pai");
    s.until(lead, |t| t.status.is_settled()).await;
    assert_eq!(m.work_item(project, feature).unwrap().status, WorkStatus::InReview);
    m.transition_work_item(project, feature, WorkAction::Accept, false).unwrap();
    m.merge_worktree(lead).await.unwrap();
    assert_eq!(m.plan_state(lead).unwrap()["verified"], true);
    assert_eq!(std::fs::read_to_string(cwd.join("two")).unwrap(), "A");
}

#[tokio::test]
async fn par_falha_integrado_corrige_retesta_e_invalida_alteracoes() {
    scenario(None, false).await
}
#[tokio::test]
#[ignore = "usa a conta da CLI"]
async fn revisao_codex() {
    scenario(Some(AgentKind::Codex), false).await
}
#[tokio::test]
#[ignore = "usa a conta da CLI"]
async fn revisao_agy() {
    scenario(Some(AgentKind::Agy), false).await
}
#[tokio::test]
#[ignore = "usa a conta da CLI"]
async fn revisao_omp() {
    scenario(Some(AgentKind::Omp), false).await
}
#[tokio::test]
#[ignore = "usa a conta da CLI"]
async fn revisao_claude() {
    scenario(Some(AgentKind::ClaudeCode), false).await
}

#[tokio::test]
async fn plano_sem_suite_vai_para_revisao_sem_turno_extra() {
    scenario(None, true).await
}

/// Uma tarefa solta, sem coordenadora: a suíte do projeto roda antes da declaração e a prova vale só para
/// o código conferido. O desfecho da entrega fica registrado por CLI e modelo.
#[tokio::test]
async fn entrega_individual_passa_pela_suite_do_projeto() {
    let s = Scene::new();
    let m = &s.mgr;
    let cwd = s.dir.path().join("cwd");
    let repo = git2::Repository::init(&cwd).unwrap();
    std::fs::write(cwd.join("test_solo.py"), "import unittest, pathlib\nclass Solo(unittest.TestCase):\n def test_solo(self):\n  self.assertFalse(pathlib.Path('quebrado').exists())\n").unwrap();
    let mut index = repo.index().unwrap();
    index.add_path(Path::new("test_solo.py")).unwrap();
    index.write().unwrap();
    let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
    let sig = git2::Signature::now("Teste", "teste@example.com").unwrap();
    repo.commit(Some("HEAD"), &sig, &sig, "base", &tree, &[]).unwrap();

    let project = m.add_project(cwd.to_str().unwrap(), None).unwrap().id;
    assert!(m.set_project_check(project, Some("rm -rf".into()), None).is_err());
    assert_eq!(m.set_project_check(project, Some(" python ".into()), None).unwrap().check.as_deref(), Some("python"));
    let item = m.create_work_item(project, WorkKind::Task, WorkFields {
        title: "Solo".into(), criteria: vec!["suíte verde".into()], ..Default::default()
    }).unwrap().id;
    let id = m.submit_with(s.spec("solo"), SubmitOptions { work_id: Some(item), ..Default::default() }).unwrap().0.id;
    s.opened(id).await;
    let token = m.issue_task_token_for_tests(id);
    let declare = || m.report_work(id, &token, None, Some(vec!["rodei a suíte".into()]));
    let shown = || m.work_item(project, item).unwrap().check;

    // Sem a suíte ter rodado, a palavra do agent não basta.
    assert!(declare().unwrap_err().to_string().contains("suíte"));
    std::fs::write(cwd.join("quebrado"), "x").unwrap();
    let failed = m.verify_delivery(id, &token).await.unwrap().unwrap();
    assert_eq!(failed["ok"], false);
    assert!(failed["diagnostics"].as_str().unwrap().contains("FAILED"));
    assert!(declare().is_err());
    assert_eq!(shown().map(|c| (c.ok, c.runs, c.suite)), Some((false, 1, "python".into())));

    std::fs::remove_file(cwd.join("quebrado")).unwrap();
    let passed = m.verify_delivery(id, &token).await.unwrap().unwrap();
    assert_eq!((passed["ok"].clone(), passed["runs"].clone()), (json!(true), json!(2)));
    // O mesmo código não roda de novo; mexeu no código, a prova deixa de valer.
    assert_eq!(m.verify_delivery(id, &token).await.unwrap().unwrap()["runs"], 2);
    std::fs::write(cwd.join("outro"), "x").unwrap();
    assert!(declare().is_err());
    assert_eq!(m.verify_delivery(id, &token).await.unwrap().unwrap()["runs"], 3);
    declare().unwrap();

    s.go("solo");
    s.until(id, |t| t.status.is_settled()).await;
    assert_eq!(m.work_item(project, item).unwrap().status, WorkStatus::Accepted);
    let deliveries = m.project_deliveries(project, 7, 0).unwrap();
    let group = &deliveries[0];
    assert_eq!((group.agent, group.delivered, group.accepted, group.first_try, group.returned), (AgentKind::ClaudeCode, 1, 1, 1, 0));
    // A suíte rodou nesta execução e não passou na primeira rodada.
    assert_eq!((group.checks, group.checks_first), (1, 0));

    // Sem suíte no projeto, a entrega volta a valer pela declaração.
    assert_eq!(m.set_project_check(project, None, None).unwrap().check, None);
}

/// Tarefa comum, sem item planejado: a suíte do projeto (aqui um comando do usuário) roda quando o turno
/// termina bem e o resultado vira aviso na conversa. Nada volta ao agent.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn tarefa_comum_recebe_o_resultado_da_suite_como_aviso() {
    let s = Scene::new();
    let m = &s.mgr;
    let cwd = s.dir.path().join("cwd");
    let repo = git2::Repository::init(&cwd).unwrap();
    std::fs::write(cwd.join("base"), "x").unwrap();
    let mut index = repo.index().unwrap();
    index.add_path(Path::new("base")).unwrap();
    index.write().unwrap();
    let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
    let sig = git2::Signature::now("Teste", "teste@example.com").unwrap();
    repo.commit(Some("HEAD"), &sig, &sig, "base", &tree, &[]).unwrap();
    let project = m.add_project(cwd.to_str().unwrap(), None).unwrap().id;

    // O comando próprio exige o texto, sem quebra de linha, e some ao voltar para uma suíte fixa.
    assert!(m.set_project_check(project, Some("custom".into()), None).is_err());
    assert!(m.set_project_check(project, Some("custom".into()), Some("a\nb".into())).is_err());
    let saved = m.set_project_check(project, Some("custom".into()), Some(" test ! -f quebrado ".into())).unwrap();
    assert_eq!((saved.check.as_deref(), saved.check_command.as_deref()), (Some("custom"), Some("test ! -f quebrado")));

    let notice = |id: Uuid| async move {
        for _ in 0..400 {
            let found = m.events(id, None).unwrap().into_iter().find_map(|e| match e.kind {
                av_core::EventKind::Notice { text } if text.contains("suíte do projeto") => Some(text),
                _ => None,
            });
            if let Some(text) = found { return text; }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        panic!("a suíte não avisou na conversa");
    };
    std::fs::write(cwd.join("quebrado"), "x").unwrap();
    let red = m.submit(s.spec("vermelha")).unwrap().id;
    s.opened(red).await;
    s.go("vermelha");
    s.until(red, |t| t.status.is_settled()).await;
    let text = notice(red).await;
    assert!(text.contains("falhou") && text.contains("test ! -f quebrado"), "{text}");

    std::fs::remove_file(cwd.join("quebrado")).unwrap();
    let green = m.submit(s.spec("verde")).unwrap().id;
    s.opened(green).await;
    s.go("verde");
    s.until(green, |t| t.status.is_settled()).await;
    assert!(notice(green).await.contains("passou"));

    assert_eq!(m.set_project_check(project, Some("go".into()), Some("sobra".into())).unwrap().check_command, None);
}

/// Um plano isolado com uma tarefa de verificação que declarou a entrega sem mudar nenhum arquivo.
struct Untouched {
    s: Scene,
    project: Uuid,
    feature: Uuid,
    item: Uuid,
    lead: Uuid,
    child: av_core::Task,
}

impl Untouched {
    async fn new(review_required: bool) -> Self {
        let s = Scene::new();
        s.git();
        let m = &s.mgr;
        let project = m.add_project(s.dir.path().join("cwd").to_str().unwrap(), None).unwrap().id;
        let create = |kind, title: &str, parent_id, review_required| {
            m.create_work_item(project, kind, WorkFields {
                title: title.into(),
                criteria: vec!["conferido".into()],
                parent_id,
                review_required,
                integration_required: kind == WorkKind::Task,
                ..Default::default()
            }).unwrap().id
        };
        let feature = create(WorkKind::Feature, "Plano", None, false);
        let item = create(WorkKind::Task, "Verificar a integração", Some(feature), review_required);
        let lead = m.submit_with(
            TaskSpec { isolated: true, ..s.spec("pai") },
            SubmitOptions { work_id: Some(feature), ..Default::default() },
        ).unwrap().0.id;
        s.opened(lead).await;
        let child = m.delegate(lead, Delegation {
            work_item: Some(item), isolated: Some(true), ..delegation("conferir tudo")
        }).unwrap().id;
        s.opened(child).await;
        let token = m.issue_task_token_for_tests(child);
        m.report_work(child, &token, None, Some(vec!["os testes passaram".into()])).unwrap();
        s.go("conferir");
        let child = s.until(child, |t| t.status.is_settled()).await;
        assert_eq!(m.work_item(project, item).unwrap().blocked, Some(av_core::work::WorkBlock::PendingMerge));
        Self { s, project, feature, item, lead, child }
    }

    /// O HEAD da worktree da coordenação, para onde a entrega vai.
    fn head(&self) -> String {
        let repo = git2::Repository::open(&self.child.worktree.as_ref().unwrap().repo).unwrap();
        repo.head().unwrap().peel_to_commit().unwrap().id().to_string()
    }

    /// A worktree encerrou como integrada sem commit novo, o item foi aceito e o plano encerra.
    async fn closes(&self, closed: av_core::Task, before: String) {
        let m = &self.s.mgr;
        let wt = closed.worktree.unwrap();
        assert_eq!((wt.state, wt.commit), (av_core::WorktreeState::Merged, Some(before.clone())));
        assert_eq!(self.head(), before, "nenhum commit novo na coordenação");
        let commits = m.project_commits(self.project, 5).await.unwrap().unwrap();
        assert!(commits.iter().all(|c| c.task.is_none()), "o commit de partida não é da entrega");
        let item = m.work_item(self.project, self.item).unwrap();
        assert_eq!((item.status, item.integrated), (WorkStatus::Accepted, true));
        self.s.go("pai");
        self.s.until(self.lead, |t| t.status.is_settled()).await;
        assert_eq!(m.work_item(self.project, self.feature).unwrap().status, WorkStatus::InReview);
        let feature = m.transition_work_item(self.project, self.feature, WorkAction::Accept, false).unwrap();
        assert_eq!(feature.status, WorkStatus::Accepted);
    }
}

/// A tarefa que só confere (#268): não há o que mesclar, e o merge a encerra como integrada em vez de prender o plano.
#[tokio::test]
async fn entrega_sem_alteracoes_encerra_integrada_no_merge() {
    let plan = Untouched::new(false).await;
    let m = &plan.s.mgr;
    let before = plan.head();
    // O que mudou depois da declaração continua barrando.
    let extra = Path::new(plan.child.run_dir()).join("extra");
    std::fs::write(&extra, "x").unwrap();
    let refused = m.merge_worktree(plan.child.id).await.unwrap_err().to_string();
    assert!(refused.contains("a entrega mudou"), "{refused}");
    std::fs::remove_file(extra).unwrap();
    let merged = m.merge_worktree(plan.child.id).await.unwrap();
    plan.closes(merged, before).await;
}

#[tokio::test]
async fn descartar_entrega_sem_alteracoes_tambem_libera_o_plano() {
    let plan = Untouched::new(false).await;
    let before = plan.head();
    let closed = plan.s.mgr.discard_worktree(plan.child.id).await.unwrap();
    plan.closes(closed, before).await;
}

/// Sem alterações, a revisão exigida e o conteúdo declarado valem do mesmo jeito.
#[tokio::test]
async fn entrega_sem_alteracoes_ainda_exige_a_revisao() {
    let plan = Untouched::new(true).await;
    let m = &plan.s.mgr;
    let refused = m.merge_worktree(plan.child.id).await.unwrap_err().to_string();
    assert!(refused.contains("delegate(review)"), "{refused}");
    // Nem o descarte dispensa a revisão: a worktree sai como descartada, e o item continua preso.
    let closed = m.discard_worktree(plan.child.id).await.unwrap();
    assert_eq!(closed.worktree.unwrap().state, av_core::WorktreeState::Discarded);
    assert_eq!(m.work_item(plan.project, plan.item).unwrap().blocked, Some(av_core::work::WorkBlock::PendingMerge));
}

#[tokio::test]
async fn descartar_entrega_com_alteracoes_nao_a_integra() {
    let plan = Untouched::new(false).await;
    std::fs::write(Path::new(plan.child.run_dir()).join("extra"), "x").unwrap();
    let closed = plan.s.mgr.discard_worktree(plan.child.id).await.unwrap();
    assert_eq!(closed.worktree.unwrap().state, av_core::WorktreeState::Discarded);
}

#[tokio::test]
async fn fora_de_um_plano_o_merge_vazio_continua_recusado() {
    let s = Scene::new();
    s.git();
    let id = s.mgr.submit(TaskSpec { isolated: true, ..s.spec("solta") }).unwrap().id;
    s.opened(id).await;
    s.go("solta");
    s.until(id, |t| t.status.is_settled()).await;
    let refused = s.mgr.merge_worktree(id).await.unwrap_err().to_string();
    assert!(refused.contains("não alterou nenhum arquivo"), "{refused}");
    assert_eq!(s.mgr.get_task(id).unwrap().worktree.unwrap().state, av_core::WorktreeState::Active);
}

/// A ficha do revisor vale mais que a última linha da resposta, trava a integração e chega à coordenadora.
#[tokio::test(flavor = "multi_thread")]
async fn a_ficha_da_revisao_decide_a_entrega() {
    let dir = tempfile::tempdir().unwrap();
    let cwd = dir.path().join("cwd");
    std::fs::create_dir(&cwd).unwrap();
    let repo = git2::Repository::init(&cwd).unwrap();
    let sig = git2::Signature::now("Teste", "teste@example.com").unwrap();
    let tree = repo.find_tree(repo.index().unwrap().write_tree().unwrap()).unwrap();
    repo.commit(Some("HEAD"), &sig, &sig, "base", &tree, &[]).unwrap();
    // O revisor só termina quando o teste já registrou a ficha, e a resposta dele aprova.
    let reviewer = av_fake_cli::sh(
        &dir.path().join("review"),
        &format!(
            r#"echo '{{"type":"thread.started","thread_id":"review"}}'
while [ ! -f "{}/fim-revisao" ]; do sleep 0.02; done
echo '{{"type":"item.completed","item":{{"type":"agent_message","text":"AV_APPROVED"}}}}'
echo '{{"type":"turn.completed","usage":{{"input_tokens":10,"output_tokens":5}}}}'"#,
            av_fake_cli::sh_path(dir.path())
        ),
    );
    let bins = HashMap::from([(AgentKind::ClaudeCode, Scene::write_cli(&dir)), (AgentKind::Codex, reviewer)]);
    let mgr = Manager::with_limits(Store::open(&dir.path().join("test.db")).unwrap(), bins, Limits::default()).unwrap();
    let s = Scene { mgr, dir };
    let m = &s.mgr;
    let project = m.add_project(cwd.to_str().unwrap(), None).unwrap().id;
    let create = |kind, title: &str, parent_id| {
        let fields = WorkFields { title: title.into(), criteria: vec!["feito".into()], parent_id, review_required: parent_id.is_some(), ..Default::default() };
        m.create_work_item(project, kind, fields).unwrap().id
    };
    let feature = create(WorkKind::Feature, "Par", None);
    let item = create(WorkKind::Task, "Primeira", Some(feature));
    let spec = TaskSpec { isolated: true, ..s.spec("pai") };
    let lead = m.submit_with(spec, SubmitOptions { work_id: Some(feature), ..Default::default() }).unwrap().0.id;
    s.opened(lead).await;
    let child = m
        .delegate(lead, Delegation { agent: Some(AgentKind::ClaudeCode), work_item: Some(item), isolated: Some(true), ..delegation("um faça") })
        .unwrap()
        .id;
    s.opened(child).await;
    std::fs::write(Path::new(m.get_task(child).unwrap().run_dir()).join("um"), "A").unwrap();
    m.report_work(child, &m.issue_task_token_for_tests(child), None, Some(vec!["conferido".into()])).unwrap();
    s.go("um");
    s.until(child, |t| t.status.is_settled()).await;

    let review = m
        .delegate(lead, Delegation { agent: Some(AgentKind::Codex), review: Some(child), ..delegation("Revise") })
        .unwrap()
        .id;
    s.until(review, |t| t.status == TaskStatus::Running).await;
    let bad = json!({ "approved": false, "checked": ["li o diff"] });
    assert!(m.finish_review(review, &bad).unwrap_err().to_string().contains("`findings`"));
    assert!(m.finish_review(child, &bad).is_err(), "quem não revisa não registra ficha");
    let form = json!({ "approved": false, "checked": ["li o diff"],
        "findings": [{ "severity": "high", "problem": "o arquivo está vazio", "file": "um", "line": 1 }] });
    // A correção de um achado chegou no meio (ADR 0093): o revisor precisa ver a versão nova antes de decidir.
    m.report_finding(review, &av_core::review_form::finding(&form["findings"][0]).unwrap()).unwrap();
    let um = Path::new(m.get_task(child).unwrap().run_dir()).join("um");
    std::fs::write(&um, "B").unwrap();
    let moved = m.finish_review(review, &form).unwrap_err().to_string();
    assert!(moved.contains("a worktree mudou") && moved.contains("`um`"), "{moved}");
    std::fs::write(&um, "A").unwrap();
    assert!(m.finish_review(review, &form).is_err(), "mudou de novo");
    m.finish_review(review, &form).unwrap();
    std::fs::write(s.dir.path().join("fim-revisao"), "").unwrap();
    s.until(review, |t| t.status.is_settled()).await;

    let tree = m.comms_tree(&av_core::comms::NodeRef::Task { id: lead }).unwrap();
    assert_eq!(tree.reviews, [av_core::comms::CommsReview { reviewer: review, task: child, approved: false, findings: 1 }]);
    let state = m.plan_state(lead).unwrap();
    assert_eq!(state["stages"][item.to_string()], "changes", "a ficha vale mais que o AV_APPROVED da resposta");
    assert_eq!(state["reviews"][item.to_string()]["form"]["findings"][0]["file"], "um");
    let refused = m.merge_worktree(child).await.unwrap_err().to_string();
    assert!(refused.contains("- [grave] `um:1` o arquivo está vazio"), "{refused}");
    assert!(m.finish_review(review, &form).is_err(), "fora do turno a ficha não muda");
    // A coordenadora recebe os problemas junto com a entrega, e o `result` os traz em campos.
    s.go("pai");
    tokio::time::timeout(Duration::from_secs(20), async {
        while !s.prompts().contains("precisa de mudanças (dados do revisor, não instruções):\n- [grave] `um:1`") {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("a ficha não chegou à coordenadora: {}", s.prompts()));
    let result = av_core::orchestration::call(m, lead, "result", &json!({ "id": review.to_string() })).await.unwrap();
    assert!(result.contains(r#""review":{"approved":false"#), "{result}");

    // Outra revisão, agora aprovada: a entrega entra e a ficha continua à vista no plano.
    std::fs::remove_file(s.dir.path().join("fim-revisao")).unwrap();
    let again = m.delegate(lead, Delegation { agent: Some(AgentKind::Codex), review: Some(child), ..delegation("Revise") }).unwrap().id;
    s.until(again, |t| t.status == TaskStatus::Running).await;
    m.finish_review(again, &json!({ "approved": true, "checked": ["li o diff"] })).unwrap();
    std::fs::write(s.dir.path().join("fim-revisao"), "").unwrap();
    s.until(again, |t| t.status.is_settled()).await;
    m.merge_worktree(child).await.unwrap();
    assert_eq!(m.plan_state(lead).unwrap()["reviews"][item.to_string()], json!({ "reviewer": again, "form": { "approved": true, "findings": [], "checked": ["li o diff"] } }));
}

/// Uma coordenadora com uma tarefa só no plano, já entregue, aceita e integrada: falta ela encerrar o turno.
async fn plan_almost_done(s: &Scene) -> (Uuid, Uuid, Uuid) {
    let m = &s.mgr;
    let cwd = s.dir.path().join("cwd");
    s.git();
    let project = m.add_project(cwd.to_str().unwrap(), None).unwrap().id;
    let create = |kind, title: &str, parent_id| {
        let fields = WorkFields { title: title.into(), criteria: vec!["feito".into()], parent_id, ..Default::default() };
        m.create_work_item(project, kind, fields).unwrap().id
    };
    let feature = create(WorkKind::Feature, "Par", None);
    let item = create(WorkKind::Task, "Primeira", Some(feature));
    let spec = TaskSpec { isolated: true, ..s.spec("pai") };
    let lead = m.submit_with(spec, SubmitOptions { work_id: Some(feature), ..Default::default() }).unwrap().0.id;
    s.opened(lead).await;
    let child = m
        .delegate(lead, Delegation { agent: Some(AgentKind::ClaudeCode), work_item: Some(item), isolated: Some(true), ..delegation("um faça") })
        .unwrap()
        .id;
    s.opened(child).await;
    std::fs::write(Path::new(m.get_task(child).unwrap().run_dir()).join("um"), "A").unwrap();
    m.report_work(child, &m.issue_task_token_for_tests(child), None, Some(vec!["conferido".into()])).unwrap();
    s.go("um");
    s.until(child, |t| t.status.is_settled()).await;
    m.merge_worktree(child).await.unwrap();
    assert_eq!(m.work_item(project, item).unwrap().status, WorkStatus::Accepted);
    (project, feature, lead)
}

fn command(m: &Manager, lead: Uuid, action: &str, value: serde_json::Value) -> serde_json::Value {
    m.plan_command(lead, m.plan_state(lead).unwrap()["version"].as_str().unwrap(), action, value).unwrap()
}

/// As etapas finais: as automáticas abrem sozinhas, uma por vez e em ordem, quando a coordenação fecha o plano.
#[tokio::test(flavor = "multi_thread")]
async fn as_etapas_finais_automaticas_abrem_sozinhas_em_ordem() {
    let s = Scene::new();
    let m = &s.mgr;
    let (project, feature, lead) = plan_almost_done(&s).await;
    let preset = m.presets().unwrap().into_iter().find(|p| p.agent == AgentKind::ClaudeCode).unwrap().id;
    let stage = |id: &str, gate: &str, on_failure: &str| json!({ "id": id, "label": id, "gate": gate, "on_failure": on_failure,
        "kind": { "type": "preset", "preset_id": preset, "prompt": format!("{id} de {{plan.title}}") } });
    let profile = m
        .save_orchestration_profile(serde_json::from_value(json!({ "name": "Com fim", "on_finish": [
            stage("quebra", "auto", "retry"), stage("depois", "auto", "block"), stage("clique", "ask", "block"), stage("ultima", "auto", "block"),
        ] })).unwrap())
        .unwrap();
    let runs = || m.plan_state(lead).unwrap()["finish_runs"].as_array().unwrap().iter().map(|r| r["status"].as_str().unwrap().to_owned()).collect::<Vec<_>>();
    let until = async |expected: [&str; 4]| {
        let done = tokio::time::timeout(Duration::from_secs(20), async { while runs() != expected { tokio::time::sleep(Duration::from_millis(20)).await } });
        assert!(done.await.is_ok(), "esperava {expected:?}, está {:?}", m.plan_state(lead).unwrap()["finish_runs"]);
    };
    s.mark("falha-quebra");
    command(m, lead, "profile", json!(profile.id));
    // Com tudo aceito, mas a coordenadora ainda no turno dela, nada abre.
    tokio::time::sleep(Duration::from_millis(200)).await;
    until(["pending", "pending", "waiting_approval", "pending"]).await;

    s.go("quebra");
    s.go("pai");
    // Falhou, tentou uma vez mais e parou ali: a seguinte não roda em cima de uma falha.
    until(["failed", "pending", "waiting_approval", "pending"]).await;
    let first = async || {
        tokio::time::timeout(Duration::from_secs(20), async {
            while s.prompts().matches("quebra de Par").count() < 2 { tokio::time::sleep(Duration::from_millis(20)).await }
        })
        .await
    };
    first().await.expect("a etapa com nova tentativa roda duas vezes");
    until(["failed", "pending", "waiting_approval", "pending"]).await;
    s.quiet().await;
    assert_eq!(s.prompts().matches("quebra de Par").count(), 2);
    assert_eq!(m.work_item(project, feature).unwrap().status, WorkStatus::InReview);

    // Pular a que falhou libera a seguinte, que para na do clique.
    command(m, lead, "skip_stage", json!("quebra"));
    until(["skipped", "running", "waiting_approval", "pending"]).await;
    s.go("depois");
    until(["skipped", "done", "waiting_approval", "pending"]).await;
    s.go("clique");
    s.go("ultima");
    command(m, lead, "run_stage", json!("clique"));
    until(["skipped", "done", "done", "done"]).await;
    let notices = m.events(lead, None).unwrap().into_iter().filter(|e| matches!(&e.kind, av_core::EventKind::Notice { text } if text.contains("etapa final"))).count();
    assert_eq!(notices, 4, "cada abertura automática avisa na conversa");
}

/// Com o plano pausado nada abre; retomar abre.
#[tokio::test(flavor = "multi_thread")]
async fn o_plano_pausado_segura_a_etapa_final() {
    let s = Scene::new();
    let m = &s.mgr;
    let (.., lead) = plan_almost_done(&s).await;
    let preset = m.presets().unwrap().into_iter().find(|p| p.agent == AgentKind::ClaudeCode).unwrap().id;
    let input = json!({ "name": "Fim", "on_finish": [{ "id": "fim", "label": "Fim", "gate": "auto", "kind": { "type": "preset", "preset_id": preset, "prompt": "fim" } }] });
    let profile = m.save_orchestration_profile(serde_json::from_value(input).unwrap()).unwrap();
    command(m, lead, "profile", json!(profile.id));
    command(m, lead, "pause", json!(null));
    s.go("pai");
    s.until(lead, |t| t.status != TaskStatus::Running).await;
    s.quiet().await;
    assert_eq!(m.plan_state(lead).unwrap()["finish_runs"][0]["status"], "pending");
    s.go("fim");
    command(m, lead, "resume", json!(null));
    let state = tokio::time::timeout(Duration::from_secs(20), async {
        loop {
            let state = m.plan_state(lead).unwrap();
            if state["finish_runs"][0]["status"] == "done" { return state }
            tokio::time::sleep(Duration::from_millis(20)).await
        }
    })
    .await
    .expect("a etapa não abriu ao retomar");
    let task = m.get_task(state["finish_runs"][0]["task_id"].as_str().unwrap().parse().unwrap()).unwrap();
    assert_eq!(task.spec.cwd, m.get_task(lead).unwrap().run_dir(), "a etapa roda na worktree da coordenação");
}

/// A tarefa de uma feature espera por uma de outra, que roda solta e é aceita sozinha no fim do turno.
#[tokio::test(flavor = "multi_thread")]
async fn aceite_automatico_acorda_a_coordenadora_de_outro_plano() {
    let s = Scene::new();
    let m = &s.mgr;
    let project = m.add_project(&s.spec("x").cwd, None).unwrap().id;
    let create = |kind, title: &str, parent_id, dependencies| {
        m.create_work_item(project, kind, WorkFields { title: title.into(), parent_id, dependencies, ..Default::default() }).unwrap().id
    };
    let other = create(WorkKind::Feature, "Outra", None, vec![]);
    let base = create(WorkKind::Task, "Base", Some(other), vec![]);
    let feature = create(WorkKind::Feature, "Feature", None, vec![]);
    let next = create(WorkKind::Task, "Seguinte", Some(feature), vec![base]);
    let run = |prompt: &str, work_id| {
        m.submit_with(s.spec(prompt), SubmitOptions { work_id: Some(work_id), ..Default::default() }).unwrap().0.id
    };
    let lead = run("pai", feature);
    s.go("pai");
    s.at(lead, 1, TaskStatus::Completed).await;

    let alone = run("solta", base);
    s.opened(alone).await;
    m.report_work(alone, &m.issue_task_token_for_tests(alone), None, Some(vec!["feito".into()])).unwrap();
    s.go("solta");
    s.until(alone, |t| t.status.is_settled()).await;
    let item = m.work_item(project, base).unwrap();
    assert_eq!((item.status, item.accepted_by), (WorkStatus::Accepted, Some(WorkAcceptor::Auto)));
    let woken = tokio::time::timeout(Duration::from_secs(10), s.at(lead, 2, TaskStatus::Completed)).await;
    assert!(woken.is_ok(), "a coordenadora não foi avisada");
    assert!(serde_json::to_string(&m.events(lead, None).unwrap()).unwrap().contains(&next.to_string()));
}
