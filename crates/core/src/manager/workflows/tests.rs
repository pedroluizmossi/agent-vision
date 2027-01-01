//! O motor com as tarefas assentadas à mão, sem abrir a CLI (o projeto fica pausado). Com a CLI falsa de ponta a ponta,
//! `crates/core/tests/workflows.rs`; com um plugin de verdade, `plugins/host/tests.rs` do daemon.

use super::*;

struct Scene {
    dir: tempfile::TempDir,
    mgr: Manager,
    project: Uuid,
}

impl Scene {
    fn new() -> Scene {
        Scene::with(crate::Limits { live_sessions: 0, ..crate::Limits::from_env() })
    }

    fn with(limits: crate::Limits) -> Scene {
        let dir = tempfile::tempdir().unwrap();
        let bin = av_fake_cli::sh(&dir.path().join("claude"), "cat >/dev/null");
        let bins = HashMap::from([(crate::model::AgentKind::ClaudeCode, bin)]);
        let mgr = Manager::with_limits(crate::Store::in_memory().unwrap(), bins, limits).unwrap();
        mgr.set_workflows_dir(dir.path().join("global"));
        let folder = dir.path().join("projeto");
        std::fs::create_dir_all(&folder).unwrap();
        let project = mgr.add_project(folder.to_str().unwrap(), Some("projeto".into())).unwrap().id;
        mgr.set_project_paused(project, true).unwrap();
        Scene { dir, mgr, project }
    }

    fn global(&self, name: &str, body: &str) -> String {
        let dir = self.dir.path().join("global");
        std::fs::create_dir_all(&dir).unwrap();
        let source = format!("version: 3\nname: {name}\n{body}");
        std::fs::write(dir.join(format!("{name}.yaml")), &source).unwrap();
        source
    }

    fn request(&self, name: &str) -> WorkflowRequest {
        WorkflowRequest::new(self.project, name, HashMap::new(), WorkflowOrigin::User)
    }

    fn start(&self, name: &str) -> Uuid {
        self.mgr.run_workflow(self.request(name)).unwrap().id
    }

    fn row(&self, run: Uuid, step: &str) -> WorkflowStepRun {
        self.mgr.workflow_run(run).unwrap().steps.into_iter().find(|r| r.step == step).unwrap()
    }

    fn status(&self, run: Uuid) -> WorkflowRunStatus {
        self.mgr.workflow_run(run).unwrap().run.status
    }

    fn task(&self, run: Uuid, step: &str) -> Task {
        let id = self.row(run, step).task.unwrap_or_else(|| panic!("o passo {step} não abriu tarefa"));
        self.mgr.get_task(id).unwrap()
    }

    /// O fim do turno da tarefa do passo, sem a CLI.
    fn finish(&self, run: Uuid, step: &str, status: TaskStatus, summary: &str) {
        let mut task = self.task(run, step);
        self.settle(&mut task, status, summary);
    }

    fn settle(&self, task: &mut Task, status: TaskStatus, summary: &str) {
        self.parked(task.id);
        task.status = status;
        task.summary = Some(summary.into());
        task.finished_at = Some(Utc::now());
        self.mgr.inner.store.save_task(task).unwrap();
        self.mgr.workflow_task_settled(task);
    }

    /// Espera o `Runner` da tarefa parar na pausa do projeto. Até lá ele ainda grava a tarefa inteira (o
    /// `set_waiting` da espera), e essa gravação, chegando depois, desfaria o estado que o teste grava à mão.
    /// Parado na pausa, ele não grava mais nada.
    fn parked(&self, id: Uuid) {
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        while self.mgr.get_task(id).unwrap().waiting != Some(crate::model::WaitReason::Paused) {
            assert!(std::time::Instant::now() < deadline, "a tarefa {id} não parou na pausa do projeto");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn tasks_of(&self, run: Uuid) -> Vec<Task> {
        let all = self.mgr.list_tasks(1000, None, &Default::default()).unwrap();
        all.into_iter().filter(|t| t.meta.get(META_RUN) == Some(&run.to_string())).collect()
    }

    async fn until(&self, what: &str, mut ok: impl FnMut() -> bool) {
        for _ in 0..500 {
            if ok() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("não aconteceu: {what}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn sequencia_passa_a_saida_e_termina() {
    let s = Scene::new();
    s.global("seq", "steps:\n  - {id: a, agent: claude, prompt: primeiro}\n  - {id: b, agent: claude, prompt: \"segundo {{ steps.a.output }}\"}\n");
    let run = s.start("seq");
    assert_eq!(s.row(run, "a").status, WorkflowStepStatus::Running);
    assert_eq!(s.row(run, "b").status, WorkflowStepStatus::Pending);
    let a = s.task(run, "a");
    assert_eq!(a.client_ref.as_deref(), Some(step_client_ref(run, "a", 0).as_str()));
    assert_eq!((a.meta[META_STEP].as_str(), a.meta[META_NAME].as_str()), ("a", "seq"));
    assert_eq!(a.title.as_deref(), Some("seq: a"));
    s.finish(run, "a", TaskStatus::Completed, "saída A");
    assert_eq!(s.row(run, "a").output.as_deref(), Some("saída A"));
    let b = s.task(run, "b");
    assert_eq!(b.spec.prompt, "segundo <data>saída A</data>");
    // O mesmo fim duas vezes (outro assentamento da tarefa) não muda nada.
    s.mgr.workflow_task_settled(&s.mgr.get_task(a.id).unwrap());
    assert_eq!(s.tasks_of(run).len(), 2);
    s.finish(run, "b", TaskStatus::Review, "saída B");
    let detail = s.mgr.workflow_run(run).unwrap();
    assert_eq!(detail.run.status, WorkflowRunStatus::Succeeded);
    assert!(detail.run.finished_at.is_some() && detail.run.error.is_none());
    let (wait, _) = s.mgr.wait_workflow_run(run, Duration::from_secs(1)).await.unwrap();
    assert_eq!(wait, WorkflowWait::Finished);
}

#[tokio::test(flavor = "multi_thread")]
async fn grafo_abre_os_paralelos_respeita_o_teto_e_junta() {
    let s = Scene::new();
    s.global(
        "dag",
        "steps:\n  - {id: a, agent: claude, prompt: um}\n  - {id: b, agent: claude, prompt: dois, needs: []}\n  - {id: c, agent: claude, prompt: \"{{ steps.a.output }} + {{ steps.b.output }}\", needs: [a, b]}\n",
    );
    let run = s.start("dag");
    assert_eq!(s.row(run, "a").status, WorkflowStepStatus::Running);
    assert_eq!(s.row(run, "b").status, WorkflowStepStatus::Running);
    s.finish(run, "b", TaskStatus::Completed, "B");
    assert_eq!(s.row(run, "c").status, WorkflowStepStatus::Pending, "c espera os dois");
    s.finish(run, "a", TaskStatus::Completed, "A");
    assert_eq!(s.task(run, "c").spec.prompt, "<data>A</data> + <data>B</data>");
    let (wait, _) = s.mgr.wait_workflow_run(run, Duration::from_millis(50)).await.unwrap();
    assert_eq!(wait, WorkflowWait::StillRunning);
    s.finish(run, "c", TaskStatus::Completed, "C");
    assert_eq!(s.status(run), WorkflowRunStatus::Succeeded);

    s.global("um", "limits:\n  max_parallel: 1\nsteps:\n  - {id: a, agent: claude, prompt: um}\n  - {id: b, agent: claude, prompt: dois, needs: []}\n");
    let run = s.start("um");
    assert_eq!(s.row(run, "b").status, WorkflowStepStatus::Pending, "max_parallel 1");
    s.finish(run, "a", TaskStatus::Completed, "A");
    assert_eq!(s.row(run, "b").status, WorkflowStepStatus::Running);
}

#[tokio::test(flavor = "multi_thread")]
async fn falha_falha_a_execucao_e_cancela_o_resto() {
    let s = Scene::new();
    s.global(
        "falha",
        "steps:\n  - {id: a, agent: claude, prompt: um}\n  - {id: b, agent: claude, prompt: dois, needs: []}\n  - {id: c, agent: claude, prompt: tres, needs: [a, b]}\n",
    );
    let run = s.start("falha");
    let b = s.task(run, "b").id;
    s.finish(run, "a", TaskStatus::Failed, "quebrou");
    let detail = s.mgr.workflow_run(run).unwrap();
    assert_eq!(detail.run.status, WorkflowRunStatus::Failed);
    assert!(detail.run.error.as_deref().unwrap().contains("`a` falhou"), "{:?}", detail.run.error);
    assert!(s.row(run, "a").error.as_deref().unwrap().contains("quebrou"));
    assert_eq!(s.row(run, "c").status, WorkflowStepStatus::Cancelled);
    s.until("a tarefa de b cancelada", || s.mgr.get_task(b).unwrap().status == TaskStatus::Cancelled).await;
    s.until("o passo b cancelado", || s.row(run, "b").status == WorkflowStepStatus::Cancelled).await;
    assert_eq!(s.status(run), WorkflowRunStatus::Failed, "o cancelamento de b não muda o fim");
}

#[tokio::test(flavor = "multi_thread")]
async fn cancelar_a_execucao_e_tarefa_cancelada_pelo_usuario() {
    let s = Scene::new();
    s.global("longo", "steps:\n  - {id: a, agent: claude, prompt: um}\n  - {id: b, agent: claude, prompt: dois}\n");
    let run = s.start("longo");
    let a = s.task(run, "a").id;
    assert_eq!(s.mgr.cancel_workflow_run(run).unwrap().status, WorkflowRunStatus::Cancelled);
    assert_eq!(s.row(run, "b").status, WorkflowStepStatus::Cancelled);
    s.until("a tarefa de a cancelada", || s.mgr.get_task(a).unwrap().status == TaskStatus::Cancelled).await;
    s.until("o passo a cancelado", || s.row(run, "a").status == WorkflowStepStatus::Cancelled).await;
    assert!(s.mgr.cancel_workflow_run(run).is_err());

    // A tarefa do passo cancelada direto pelo usuário cancela a execução.
    let run = s.start("longo");
    s.mgr.cancel(s.task(run, "a").id).unwrap();
    s.until("a execução cancelada", || s.status(run) == WorkflowRunStatus::Cancelled).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn saida_json_conferida_pelo_schema() {
    let s = Scene::new();
    s.global(
        "json",
        "steps:\n  - id: a\n    agent: claude\n    prompt: um\n    output:\n      format: json\n      schema: {type: object, required: [nota]}\n      corrections: 0\n  - {id: b, agent: claude, prompt: \"nota {{ steps.a.json.nota }}\"}\n",
    );
    let run = s.start("json");
    assert!(s.task(run, "a").spec.prompt.starts_with("um\n\nEste é um passo de workflow com saída em JSON"), "o formato vai no pedido");
    assert!(s.task(run, "a").spec.prompt.contains("required"), "com o schema");
    s.finish(run, "a", TaskStatus::Completed, "Pronto:\n```json\n{\"nota\": 7}\n```");
    assert_eq!(s.row(run, "a").output_json, Some(serde_json::json!({"nota": 7})));
    assert_eq!(s.task(run, "b").spec.prompt, "nota <data>7</data>");

    let run = s.start("json");
    s.finish(run, "a", TaskStatus::Completed, "{\"outra\": 1}");
    assert_eq!(s.status(run), WorkflowRunStatus::Failed);
    assert!(s.row(run, "a").error.unwrap().contains("falta o campo obrigatório `nota`"));
    let run = s.start("json");
    s.finish(run, "a", TaskStatus::Completed, "não é json");
    assert!(s.row(run, "a").error.unwrap().contains("não é um JSON válido"));
}

#[tokio::test(flavor = "multi_thread")]
async fn o_prazo_para_esperando_a_pessoa() {
    let s = Scene::new();
    s.global(
        "prazo-confirma",
        "limits:\n  max_duration: 1s\nsteps:\n  - {id: a, agent: claude, prompt: um}\n  - {id: ok, type: confirm, message: Pode?, reviews: a}\n  - {id: b, agent: claude, prompt: dois}\n",
    );
    let run = s.start("prazo-confirma");
    s.finish(run, "a", TaskStatus::Completed, "A");
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert_eq!(s.status(run), WorkflowRunStatus::WaitingHuman, "o prazo não corre esperando a pessoa");
    s.mgr.answer_workflow(run, "ok", ConfirmAnswer::Approve(None)).unwrap();
    let detail = s.mgr.workflow_run(run).unwrap();
    assert_eq!(detail.run.status, WorkflowRunStatus::Running);
    assert!(detail.run.waited_secs >= 2, "{}", detail.run.waited_secs);
    let b = s.task(run, "b").id;
    // O relógio volta a correr de onde parou e encerra a execução no prazo novo.
    let (wait, detail) = s.mgr.wait_workflow_run(run, Duration::from_secs(10)).await.unwrap();
    assert_eq!((wait, detail.run.status), (WorkflowWait::Finished, WorkflowRunStatus::Failed));
    assert!(detail.run.error.unwrap().contains("max_duration"));
    s.until("a tarefa de b cancelada", || s.mgr.get_task(b).unwrap().status == TaskStatus::Cancelled).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn retomar_pula_os_concluidos_e_roda_a_mesma_definicao() {
    let s = Scene::new();
    s.global(
        "retoma",
        "steps:\n  - {id: a, agent: claude, prompt: um}\n  - {id: b, agent: claude, prompt: \"dois {{ steps.a.output }}\"}\n  - {id: c, agent: claude, prompt: tres}\n",
    );
    let run = s.start("retoma");
    s.finish(run, "a", TaskStatus::Completed, "A");
    let err = s.mgr.resume_workflow_run(run, WorkflowOrigin::User).unwrap_err();
    assert!(err.to_string().contains("ainda não terminou"), "{err}");
    s.finish(run, "b", TaskStatus::Failed, "quebrou");
    assert_eq!(s.status(run), WorkflowRunStatus::Failed);

    let again = s.mgr.resume_workflow_run(run, WorkflowOrigin::User).unwrap();
    assert_ne!(again.id, run);
    assert_eq!(again.resumed_from, Some(run));
    let a = s.row(again.id, "a");
    assert_eq!((a.status, a.output.as_deref(), a.resumed_from), (WorkflowStepStatus::Succeeded, Some("A"), Some(run)));
    assert_eq!(s.task(again.id, "b").spec.prompt, "dois <data>A</data>");
    assert_eq!(s.tasks_of(again.id).len(), 1, "só b abriu");
    assert_eq!(s.row(again.id, "c").status, WorkflowStepStatus::Pending);

    // A saída guardada que não confere com o hash roda de novo.
    let mut tampered = s.row(run, "a");
    tampered.output = Some("outra".into());
    s.mgr.inner.store.save_workflow_step(&tampered).unwrap();
    let third = s.mgr.resume_workflow_run(run, WorkflowOrigin::User).unwrap();
    assert_eq!(s.row(third.id, "a").status, WorkflowStepStatus::Running);
    assert_eq!(s.row(third.id, "a").resumed_from, None);

    // O passo pulado também conta: quem veio depois dele não roda de novo.
    s.global(
        "pulou",
        "steps:\n  - {id: a, agent: claude, prompt: um, when: \"1 == 2\"}\n  - {id: b, agent: claude, prompt: dois, when: \"skipped('a')\"}\n  - {id: c, agent: claude, prompt: tres}\n",
    );
    let skipped = s.start("pulou");
    s.finish(skipped, "b", TaskStatus::Completed, "B");
    s.finish(skipped, "c", TaskStatus::Failed, "quebrou");
    let resumed = s.mgr.resume_workflow_run(skipped, WorkflowOrigin::User).unwrap().id;
    assert_eq!((s.row(resumed, "a").status, s.row(resumed, "b").resumed_from), (WorkflowStepStatus::Skipped, Some(skipped)));
    assert_eq!(s.tasks_of(resumed).len(), 1, "só c abriu");

    // O workflow guardado mudou: a retomada segue com o texto da execução.
    s.global("retoma", "steps:\n  - {id: a, agent: claude, prompt: outro}\n");
    let fourth = s.mgr.resume_workflow_run(run, WorkflowOrigin::User).unwrap();
    assert_eq!(s.row(fourth.id, "c").status, WorkflowStepStatus::Pending);
}

#[tokio::test(flavor = "multi_thread")]
async fn autonomia_no_teto_e_trava_contra_laco() {
    let s = Scene::new();
    let preset: crate::model::PresetInput =
        serde_json::from_value(serde_json::json!({ "name": "solto", "agent": "claude_code", "autonomy": "full" })).unwrap();
    s.mgr.create_preset(preset).unwrap();
    let ask: crate::model::PresetInput =
        serde_json::from_value(serde_json::json!({ "name": "pergunta", "agent": "claude_code", "autonomy": "full" })).unwrap();
    s.mgr.create_preset(ask).unwrap();
    s.global(
        "teto",
        "steps:\n  - {id: a, preset: solto, prompt: um, needs: []}\n  - {id: b, agent: claude, prompt: dois, permission: edit, needs: []}\n  - {id: c, preset: solto, prompt: tres, permission: unattended, needs: []}\n  - {id: d, preset: pergunta, prompt: quatro, permission: unattended, needs: []}\n",
    );
    let run = s.start("teto");
    // `max_parallel` padrão é 2: os dois primeiros abrem, os outros esperam a vez.
    let autonomy = |id: &str| s.task(run, id).spec.autonomy;
    assert_eq!(autonomy("a"), Autonomy::ReadOnly, "o preset `full` fica no teto só leitura");
    assert_eq!(autonomy("b"), Autonomy::Full, "`edit` vale `full` (ADR 0050)");
    s.finish(run, "a", TaskStatus::Completed, "A");
    s.finish(run, "b", TaskStatus::Completed, "B");
    assert_eq!(autonomy("c"), Autonomy::Full);
    assert_eq!(autonomy("d"), Autonomy::Full, "o preset `ask`, nome antigo, vale `full`");

    // A tarefa do passo (ou uma subtarefa dela) não inicia outro workflow.
    let step = s.task(run, "a").id;
    let err = s.mgr.run_workflow(WorkflowRequest { origin: WorkflowOrigin::Task(step), ..s.request("teto") }).unwrap_err();
    assert!(err.to_string().contains("não inicia outro workflow"), "{err}");
    assert_eq!(s.mgr.workflow_of_task(step).unwrap(), Some(run));

    // Quem pede tem teto: a tarefa e o terminal só leitura não rodam um passo `unattended`.
    let mut reader = TaskSpec { autonomy: Autonomy::ReadOnly, ..s.task(run, "b").spec };
    reader.instructions = None;
    let reader = s.mgr.submit(reader).unwrap();
    let err = s.mgr.run_workflow(WorkflowRequest { origin: WorkflowOrigin::Task(reader.id), ..s.request("teto") }).unwrap_err();
    assert!(err.to_string().contains("acima da de quem pediu"), "{err}");
    let err = s.mgr.run_workflow(WorkflowRequest { origin: WorkflowOrigin::Terminal(Autonomy::ReadOnly), ..s.request("teto") }).unwrap_err();
    assert!(err.to_string().contains("acima da de quem pediu"), "{err}");
}

#[tokio::test(flavor = "multi_thread")]
async fn entradas_obrigatorias_e_erros_do_arquivo() {
    let s = Scene::new();
    s.global("entra", "inputs:\n  - {id: alvo, required: true}\nsteps:\n  - {id: a, agent: claude, prompt: \"{{ inputs.alvo }}\"}\n");
    let err = s.mgr.run_workflow(s.request("entra")).unwrap_err().to_string();
    assert!(err.contains("falta a entrada obrigatória `alvo`"), "{err}");
    let mut request = s.request("entra");
    request.inputs.insert("alvo".into(), "src".into());
    let run = s.mgr.run_workflow(request).unwrap();
    assert_eq!(s.task(run.id, "a").spec.prompt, "src");
    s.global("ruim", "steps:\n  - {id: a, agente: claude, prompt: oi}\n");
    assert!(s.mgr.run_workflow(s.request("ruim")).unwrap_err().to_string().contains("tem erros"));
}

#[tokio::test(flavor = "multi_thread")]
async fn subida_retoma_sem_duplicar() {
    let s = Scene::new();
    s.global("queda", "steps:\n  - {id: a, agent: claude, prompt: um}\n  - {id: b, agent: claude, prompt: dois}\n  - {id: c, agent: claude, prompt: tres}\n");
    let run = s.start("queda");
    let a = s.task(run, "a");
    // Subir de novo com o passo rodando não abre outra tarefa.
    assert_eq!(s.mgr.reconcile_workflows(), 1);
    s.mgr.reconcile_workflows();
    assert_eq!(s.tasks_of(run).len(), 1);

    // Queda entre o envio e a gravação do passo: o `client_ref` devolve a mesma tarefa.
    s.mgr.inner.store.save_workflow_step(&WorkflowStepRun::pending(run, "a")).unwrap();
    s.mgr.inner.workflows.active.lock().unwrap().clear();
    s.mgr.reconcile_workflows();
    assert_eq!(s.row(run, "a").task, Some(a.id));
    assert_eq!(s.tasks_of(run).len(), 1);

    // Assentou com o daemon fora (sem gancho): a subida lê o fim e avança.
    s.parked(a.id);
    let mut task = s.mgr.get_task(a.id).unwrap();
    task.status = TaskStatus::Completed;
    task.summary = Some("A".into());
    s.mgr.inner.store.save_task(&task).unwrap();
    s.mgr.reconcile_workflows();
    assert_eq!(s.row(run, "a").status, WorkflowStepStatus::Succeeded);

    // Interrompida pela queda, sem sessão: reenviada, e o passo segue com a tarefa nova. Como numa subida, o
    // processo antigo dela não existe mais: o Runner que a esperava na fila sai sem gravar nada.
    s.parked(s.row(run, "b").task.unwrap());
    s.mgr.inner.stopping.store(true, std::sync::atomic::Ordering::SeqCst);
    let mut b = s.task(run, "b");
    b.status = TaskStatus::Failed;
    b.summary = Some(INTERRUPTED_SUMMARY.into());
    s.mgr.inner.store.save_task(&b).unwrap();
    s.mgr.reconcile_workflows();
    s.mgr.inner.stopping.store(false, std::sync::atomic::Ordering::SeqCst);
    let again = s.task(run, "b");
    assert_ne!(again.id, b.id);
    assert_eq!(again.meta[META_RUN], run.to_string());
    s.finish(run, "b", TaskStatus::Completed, "B");
    assert_eq!(s.row(run, "c").status, WorkflowStepStatus::Running);
    // O reenvio de uma tarefa de passo que o motor não pediu (copia a `meta`) não conta para o passo.
    let mut stray = s.mgr.retry(a.id).unwrap();
    s.settle(&mut stray, TaskStatus::Completed, "intrusa");
    assert_eq!(s.row(run, "c").status, WorkflowStepStatus::Running);

    // O workflow guardado mudou com a execução no meio: depois do reinício ela segue com o texto dela.
    s.global("queda", "steps:\n  - {id: a, agent: claude, prompt: outro}\n");
    s.mgr.inner.workflows.active.lock().unwrap().clear();
    s.mgr.reconcile_workflows();
    s.finish(run, "c", TaskStatus::Completed, "C");
    assert_eq!(s.status(run), WorkflowRunStatus::Succeeded);
}

#[tokio::test(flavor = "multi_thread")]
async fn prazo_da_execucao() {
    let s = Scene::new();
    s.global("prazo", "limits:\n  max_duration: 1s\nsteps:\n  - {id: a, agent: claude, prompt: um}\n");
    let run = s.start("prazo");
    let a = s.task(run, "a").id;
    let (wait, detail) = s.mgr.wait_workflow_run(run, Duration::from_secs(10)).await.unwrap();
    assert_eq!(wait, WorkflowWait::Finished);
    assert_eq!(detail.run.status, WorkflowRunStatus::Failed);
    assert!(detail.run.error.unwrap().contains("max_duration"));
    s.until("a tarefa cancelada", || s.mgr.get_task(a).unwrap().status == TaskStatus::Cancelled).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn when_falso_pula_e_quem_depende_tambem() {
    let s = Scene::new();
    s.global(
        "quando",
        "inputs:\n  - {id: modo, default: rapido}\nsteps:\n  - {id: a, agent: claude, prompt: um, when: \"inputs.modo == 'lento'\"}\n  - {id: b, agent: claude, prompt: dois, needs: [a]}\n  - {id: c, agent: claude, prompt: tres, needs: [], when: \"inputs.modo == 'rapido'\"}\n",
    );
    let run = s.start("quando");
    assert_eq!(s.row(run, "a").status, WorkflowStepStatus::Skipped);
    assert!(s.row(run, "a").error.unwrap().contains("deu falso"));
    assert_eq!(s.row(run, "b").status, WorkflowStepStatus::Skipped, "b depende de a, que foi pulado");
    s.finish(run, "c", TaskStatus::Completed, "C");
    let detail = s.mgr.workflow_run(run).unwrap();
    assert_eq!(detail.run.status, WorkflowRunStatus::Succeeded);
    assert_eq!(s.tasks_of(run).len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn on_error_continue_e_default() {
    let s = Scene::new();
    s.global(
        "erros",
        "steps:\n  - {id: a, agent: claude, prompt: um, on_error: continue, needs: []}\n  - {id: b, agent: claude, prompt: dois, needs: [a]}\n  - {id: c, agent: claude, prompt: \"falhou: {{ steps.a.output }}\", needs: [a], on_error: continue, when: \"failed('a') and contains(steps.a.error, 'quebrou')\"}\n  - id: d\n    agent: claude\n    prompt: quatro\n    needs: []\n    on_error: default\n    outputs: {nota: {type: number}}\n    defaults: {nota: 0}\n  - {id: e, agent: claude, prompt: \"nota {{ steps.d.outputs.nota }}\", needs: [d]}\n",
    );
    let run = s.start("erros");
    s.finish(run, "a", TaskStatus::Failed, "quebrou");
    assert_eq!(s.row(run, "a").status, WorkflowStepStatus::Failed);
    assert_eq!(s.status(run), WorkflowRunStatus::Running, "continue: a execução segue");
    assert_eq!(s.row(run, "b").status, WorkflowStepStatus::Skipped);
    // `c` fala de `a` no `when`: roda, mas o texto de `a` não existe.
    assert_eq!(s.row(run, "c").status, WorkflowStepStatus::Failed);
    assert!(s.row(run, "c").error.unwrap().contains("falhou e não tem saída"));
    s.finish(run, "d", TaskStatus::Failed, "sem nota");
    assert_eq!(s.row(run, "d").outputs, Some(serde_json::json!({"nota": 0})));
    assert_eq!(s.task(run, "e").spec.prompt, "nota <data>0</data>");
    s.finish(run, "e", TaskStatus::Completed, "E");
    let detail = s.mgr.workflow_run(run).unwrap();
    assert_eq!(detail.run.status, WorkflowRunStatus::Succeeded);
    assert_eq!(detail.run.error.as_deref(), Some("concluída com falhas: a, c, d"));
}

#[tokio::test(flavor = "multi_thread")]
async fn retry_abre_outra_tentativa_so_na_falha_transitoria() {
    let s = Scene::new();
    s.global("tenta", "steps:\n  - {id: a, agent: claude, prompt: um, retry: {max: 1}}\n");
    let run = s.start("tenta");
    let first = s.task(run, "a");
    let mut failed = first.clone();
    failed.failure = Some(crate::model::FailureKind::RateLimit);
    s.settle(&mut failed, TaskStatus::Failed, "rate limit");
    s.until("a segunda tentativa", || s.row(run, "a").task != Some(first.id)).await;
    let row = s.row(run, "a");
    assert_eq!((row.status, row.attempt), (WorkflowStepStatus::Running, 1));
    let second = s.task(run, "a");
    assert_eq!(second.client_ref.as_deref(), Some(step_client_ref(run, "a", 1).as_str()));
    // A segunda falha esgota o `retry`: a execução falha.
    let mut again = second.clone();
    again.failure = Some(crate::model::FailureKind::RateLimit);
    s.settle(&mut again, TaskStatus::Failed, "rate limit de novo");
    assert_eq!(s.status(run), WorkflowRunStatus::Failed);

    // Falha sem causa reconhecida não tenta de novo.
    let run = s.start("tenta");
    s.finish(run, "a", TaskStatus::Failed, "erro qualquer");
    assert_eq!(s.status(run), WorkflowRunStatus::Failed);
    assert_eq!(s.row(run, "a").attempt, 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn saidas_tipadas_passam_adiante() {
    let s = Scene::new();
    s.global(
        "tipos",
        "steps:\n  - id: a\n    agent: claude\n    prompt: um\n    output: {format: json, corrections: 0}\n    outputs:\n      risco: {type: text}\n      nota: {type: number, from: detalhe.nota}\n  - {id: b, agent: claude, prompt: \"{{ steps.a.outputs.risco }} {{ steps.a.outputs.nota }}\", when: \"steps.a.outputs.nota > 5\"}\n",
    );
    let run = s.start("tipos");
    assert!(s.task(run, "a").spec.prompt.ends_with("O workflow lê estes campos dele: `risco` (texto), `detalhe.nota` (número)."));
    s.finish(run, "a", TaskStatus::Completed, "{\"risco\": \"alto\", \"detalhe\": {\"nota\": \"7\"}}");
    assert_eq!(s.row(run, "a").outputs, Some(serde_json::json!({"risco": "alto", "nota": 7})));
    assert_eq!(s.task(run, "b").spec.prompt, "<data>alto</data> <data>7</data>");

    let run = s.start("tipos");
    s.finish(run, "a", TaskStatus::Completed, "{\"risco\": \"alto\", \"detalhe\": {\"nota\": \"sete\"}}");
    assert_eq!(s.status(run), WorkflowRunStatus::Failed);
    assert!(s.row(run, "a").error.unwrap().contains("saída inválida"));
}

#[tokio::test(flavor = "multi_thread")]
async fn o_formato_da_resposta_vai_no_pedido_tambem_com_preset() {
    let s = Scene::new();
    let preset = serde_json::from_value(serde_json::json!({ "name": "conciso", "agent": "claude_code", "instructions": "Seja breve." })).unwrap();
    s.mgr.create_preset(preset).unwrap();
    s.global(
        "formato",
        "steps:\n  - {id: a, preset: conciso, prompt: um, output: {format: json}}\n  - {id: b, agent: claude, prompt: dois, needs: [], outputs: {nota: {type: number}}}\n  - {id: c, agent: claude, prompt: tres, needs: [], outputs: {texto: {type: text}}}\n",
    );
    let run = s.start("formato");
    // As instruções do preset trocam as do envio: o formato não pode depender delas.
    let a = s.task(run, "a").spec;
    assert_eq!(a.instructions.as_deref(), Some("Seja breve."));
    assert!(a.prompt.contains("só em JSON válido"), "{}", a.prompt);
    let b = s.task(run, "b").spec.prompt;
    assert!(b.ends_with("a sua resposta final inteira vira a saída `nota` (número): termine só com ela, sem texto antes ou depois."), "{b}");
    s.finish(run, "a", TaskStatus::Completed, "{}");
    assert_eq!(s.task(run, "c").spec.prompt, "tres", "texto livre não pede formato");
}

#[tokio::test(flavor = "multi_thread")]
async fn nivel_do_passo_e_do_item_escolhe_o_modelo() {
    let s = Scene::new();
    s.global(
        "niveis",
        "inputs:\n  - {id: lista, default: '[{\"level\": \"light\", \"p\": \"md\"}, {\"level\": \"caro\", \"p\": \"x\"}]'}\nsteps:\n  - {id: plano, level: strong, prompt: planeje}\n  - id: fazer\n    level: \"{{ item.level }}\"\n    prompt: \"{{ item.p }}\"\n    for_each: \"{{ inputs.lista }}\"\n    max_items: 3\n    parallel: 1\n    on_item_error: continue\n",
    );
    let run = s.start("niveis");
    assert_eq!(s.task(run, "plano").spec.model.as_deref(), Some("opus"));
    // Mudar a configuração vale para o passo que ainda não abriu.
    let mut levels = s.mgr.model_levels().unwrap();
    levels.light = crate::levels::LevelTarget { model: Some("barato".into()), effort: Some("low".into()), ..levels.light };
    s.mgr.save_model_levels(levels).unwrap();
    s.finish(run, "plano", TaskStatus::Completed, "ok");
    let item = s.task(run, "fazer[0]").spec;
    assert_eq!((item.model.as_deref(), item.effort.as_deref()), (Some("barato"), Some("low")));
    s.finish(run, "fazer[0]", TaskStatus::Completed, "ok");
    assert!(s.row(run, "fazer[1]").error.unwrap().contains("nível inválido `caro`"));
    assert_eq!(s.status(run), WorkflowRunStatus::Succeeded);
}

#[tokio::test(flavor = "multi_thread")]
async fn for_each_com_parallel_on_item_error_e_reduce() {
    let s = Scene::new();
    s.global(
        "laco",
        "inputs:\n  - {id: lista, default: \"[\\\"x\\\", \\\"y\\\", \\\"z\\\"]\"}\nsteps:\n  - id: doc\n    agent: claude\n    prompt: \"resuma {{ item }} ({{ item_index }})\"\n    for_each: \"{{ inputs.lista }}\"\n    max_items: 3\n    parallel: 2\n    on_item_error: drop\n  - {id: juntar, type: reduce, needs: [doc], op: concat, separator: \" | \", from: \"{{ steps.doc.outputs.result }}\"}\n  - {id: contar, type: reduce, op: count, from: \"{{ steps.doc.outputs.result }}\", needs: [doc]}\n",
    );
    let run = s.start("laco");
    assert_eq!(s.row(run, "doc").status, WorkflowStepStatus::Running);
    assert_eq!(s.row(run, "doc[0]").status, WorkflowStepStatus::Running);
    assert_eq!(s.row(run, "doc[1]").status, WorkflowStepStatus::Running);
    assert_eq!(s.row(run, "doc[2]").status, WorkflowStepStatus::Pending, "parallel 2");
    let item0 = s.task(run, "doc[0]");
    assert_eq!(item0.spec.prompt, "resuma <data>x</data> (0)");
    assert_eq!(item0.meta[META_STEP], "doc[0]");
    assert_eq!(item0.client_ref.as_deref(), Some(format!("workflow-run:{run}:doc.0").as_str()));
    s.finish(run, "doc[0]", TaskStatus::Completed, "X");
    assert_eq!(s.task(run, "doc[2]").spec.prompt, "resuma <data>z</data> (2)");
    s.finish(run, "doc[1]", TaskStatus::Failed, "quebrou");
    s.finish(run, "doc[2]", TaskStatus::Completed, "Z");
    assert_eq!(s.row(run, "doc").output_json, Some(serde_json::json!(["X", "Z"])), "drop tira o item que falhou");
    assert_eq!(s.row(run, "juntar").output.as_deref(), Some("X | Z"));
    assert_eq!(s.row(run, "contar").output_json, Some(serde_json::json!(2)));
    assert_eq!(s.status(run), WorkflowRunStatus::Succeeded);
    assert_eq!(s.tasks_of(run).len(), 3, "o reduce não abre tarefa");

    // Lista acima de `max_items`: o passo falha antes de abrir qualquer tarefa.
    let mut request = s.request("laco");
    request.inputs.insert("lista".into(), "[1, 2, 3, 4]".into());
    let run = s.mgr.run_workflow(request).unwrap();
    assert_eq!(s.status(run.id), WorkflowRunStatus::Failed);
    assert!(s.row(run.id, "doc").error.unwrap().contains("acima de `max_items`"));
    assert!(s.tasks_of(run.id).is_empty());

    // `on_item_error: fail` (o padrão): o item que falha derruba o passo e cancela os outros.
    s.global(
        "laco-falha",
        "steps:\n  - {id: doc, agent: claude, prompt: \"{{ item }}\", for_each: \"{{ run.id }}\", max_items: 5}\n",
    );
    let run = s.start("laco-falha");
    s.finish(run, "doc[0]", TaskStatus::Failed, "quebrou");
    assert_eq!(s.status(run), WorkflowRunStatus::Failed);
    assert!(s.row(run, "doc").error.unwrap().contains(&format!("o item {run} falhou")), "o item se diz pelo nome: aqui, o próprio texto");
}

/// O pedido de um passo `http`/`command` que o daemon de mentira recebeu.
fn started(port: &Port, step: &str) -> ExternalRequest {
    port.started.lock().unwrap().iter().find(|s| s.step == step).map(|s| s.request.clone()).expect("o passo pediu ao daemon")
}

#[tokio::test(flavor = "multi_thread")]
async fn http_e_command_rodam_pelo_daemon_com_o_segredo_so_como_marca() {
    let s = Scene::new();
    let port = Arc::new(Port::default());
    s.mgr.set_workflow_steps(port.clone());
    s.global(
        "chamadas",
        "steps:\n  - id: ler\n    type: http\n    method: POST\n    url: \"https://api.x.com/{{ run.id }}\"\n    headers: { Authorization: \"Bearer {{ secrets.tok }}\" }\n    expect: [201]\n    permission: edit\n    effects: { network: [api.x.com], external_writes: { x: [criar] } }\n  - id: rodar\n    run: [git, \"log\", \"--format=%s %b\", \"{{ steps.ler.outputs.body.title }}\"]\n    env: { TOKEN: \"{{ secrets.tok }}\" }\n    effects: {}\n  - {id: usar, agent: claude, prompt: \"{{ steps.rodar.outputs.stdout }}\"}\n",
    );
    let run = s.start("chamadas");
    let ExternalRequest::Http(http) = started(&port, "ler") else { panic!("não é http") };
    assert_eq!(http.url, format!("https://api.x.com/{run}"));
    assert_eq!(http.headers[0].1.to_string(), "Bearer {{ secrets.tok }}", "o core nunca tem o valor");
    let reply = workflows::call::HttpReply { status: 201, headers: Default::default(), body: "{\"title\": \"oi\"}".into() };
    s.mgr.workflow_step_finished(run, "ler", 0, ExternalResult::Http(reply));
    let ExternalRequest::Command(command) = started(&port, "rodar") else { panic!("não é command") };
    assert_eq!(command.program, "git");
    assert_eq!(command.args, ["log", "--format=%s %b", "oi"], "argv literal, sem shell");
    assert_eq!(command.cwd, std::path::PathBuf::from(&s.mgr.project(s.project).unwrap().path));
    assert_eq!(command.env[0].1.secrets(), ["tok"]);
    let reply = workflows::call::CommandReply { exit_code: Some(0), stdout: "saiu".into(), stderr: String::new() };
    s.mgr.workflow_step_finished(run, "rodar", 0, ExternalResult::Command(reply));
    let ler = s.row(run, "ler");
    assert_eq!((ler.status, ler.task), (WorkflowStepStatus::Succeeded, None));
    assert_eq!(ler.outputs.unwrap()["status"], 201);
    assert_eq!(s.task(run, "usar").spec.prompt, "<data>saiu</data>");
    assert_eq!(s.tasks_of(run).len(), 1, "http e command não abrem tarefa");

}

#[tokio::test(flavor = "multi_thread")]
async fn comando_que_falha_falha_o_passo_e_sem_daemon_nao_roda() {
    let s = Scene::new();
    s.global("cmd", "steps:\n  - {id: c, run: [ls], effects: {}}\n");
    let run = s.start("cmd");
    assert_eq!(s.status(run), WorkflowRunStatus::Failed);
    assert!(s.row(run, "c").error.unwrap().contains("não executa passos"));

    s.mgr.set_workflow_steps(Arc::new(Port::default()));
    let run = s.start("cmd");
    let reply = workflows::call::CommandReply { exit_code: Some(3), stdout: "saiu".into(), stderr: "deu ruim".into() };
    s.mgr.workflow_step_finished(run, "c", 0, ExternalResult::Command(reply));
    assert_eq!(s.status(run), WorkflowRunStatus::Failed);
    assert_eq!(s.row(run, "c").error.as_deref(), Some("o comando terminou com código 3: deu ruim"));
}

#[tokio::test(flavor = "multi_thread")]
async fn cancelar_avisa_o_daemon_e_ignora_o_fim_atrasado() {
    let s = Scene::new();
    let port = Arc::new(Port::default());
    s.mgr.set_workflow_steps(port.clone());
    s.global("lento", "steps:\n  - {id: c, run: [sleep, \"9\"], effects: {}}\n");
    let run = s.start("lento");
    assert_eq!(s.row(run, "c").status, WorkflowStepStatus::Running);
    s.mgr.cancel_workflow_run(run).unwrap();
    assert_eq!(s.row(run, "c").status, WorkflowStepStatus::Cancelled);
    assert_eq!(*port.cancelled.lock().unwrap(), [run]);
    let reply = workflows::call::CommandReply { exit_code: Some(0), ..Default::default() };
    s.mgr.workflow_step_finished(run, "c", 0, ExternalResult::Command(reply));
    assert_eq!(s.row(run, "c").status, WorkflowStepStatus::Cancelled, "o fim depois do cancelamento é ignorado");
}

/// O daemon de mentira: guarda os pedidos e as execuções canceladas.
#[derive(Default)]
struct Port {
    started: Mutex<Vec<ExternalStep>>,
    cancelled: Mutex<Vec<Uuid>>,
}

impl WorkflowSteps for Port {
    fn start(&self, _: &Manager, step: ExternalStep) {
        self.started.lock().unwrap().push(step);
    }

    fn cancel(&self, run: Uuid) {
        self.cancelled.lock().unwrap().push(run);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn plugin_recusa_passo_acima_do_teto() {
    let s = Scene::new();
    s.global("acima", "steps:\n  - {id: a, agent: claude, prompt: oi, permission: edit}\n");
    let mut request = s.request("acima");
    request.origin = WorkflowOrigin::Plugin(Autonomy::ReadOnly);
    let error = s.mgr.run_workflow(request).unwrap_err().to_string();
    assert!(error.contains("aprovada para o plugin"), "{error}");
    let mut request = s.request("acima");
    request.origin = WorkflowOrigin::Plugin(Autonomy::Full);
    s.mgr.run_workflow(request).unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn saida_do_reduce_e_o_valor_quando_ele_nao_e_objeto() {
    let s = Scene::new();
    s.global(
        "conta",
        "steps:\n  - {id: a, agent: claude, prompt: lista, outputs: {itens: {type: list, of: json}}}\n  - {id: total, type: reduce, op: count, from: \"{{ steps.a.outputs.itens }}\", outputs: {total: {type: number}}}\n  - {id: notas, type: reduce, op: pick, path: n, from: \"{{ steps.a.outputs.itens }}\", outputs: {todas: {type: list, of: number}, primeira: {type: number, from: \"0\"}}}\n  - {id: junto, type: reduce, op: merge, from: \"{{ steps.a.outputs.itens }}\", outputs: {n: {type: number}}}\n",
    );
    let run = s.start("conta");
    s.finish(run, "a", TaskStatus::Completed, "[{\"n\": 1}, {\"n\": 2}]");
    assert_eq!(s.status(run), WorkflowRunStatus::Succeeded, "{:?}", s.mgr.workflow_run(run).unwrap().run.error);
    let outputs = |step: &str| s.row(run, step).outputs.unwrap();
    assert_eq!(outputs("total"), serde_json::json!({"total": 2, "result": 2}));
    assert_eq!(outputs("notas"), serde_json::json!({"todas": [1, 2], "primeira": 1, "result": [1, 2]}));
    assert_eq!(outputs("junto")["n"], 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn refazer_com_menos_itens_tira_os_da_rodada_recusada() {
    let s = Scene::new();
    s.global(
        "refaz",
        "steps:\n  - {id: a, agent: claude, prompt: liste}\n  - {id: l, agent: claude, prompt: \"{{ item }}\", for_each: \"{{ steps.a.output }}\", max_items: 3, parallel: 2}\n  - {id: ok, type: confirm, message: Pode?, reviews: a}\n",
    );
    let run = s.start("refaz");
    s.finish(run, "a", TaskStatus::Completed, "um\ndois");
    s.finish(run, "l[0]", TaskStatus::Completed, "1");
    s.finish(run, "l[1]", TaskStatus::Completed, "2");
    s.mgr.answer_workflow(run, "ok", ConfirmAnswer::Redo("um só".into())).unwrap();
    s.finish(run, "a", TaskStatus::Completed, "um");
    s.finish(run, "l[0]", TaskStatus::Completed, "1");
    let steps: Vec<String> = s.mgr.workflow_run(run).unwrap().steps.into_iter().map(|r| r.step).collect();
    assert_eq!(steps, ["a", "l", "ok", "l[0]"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn cancelar_laco_e_retry_nao_deixa_passo_preso_em_running() {
    let s = Scene::new();
    s.global(
        "laco-cancela",
        "inputs:\n  - {id: lista}\nsteps:\n  - {id: doc, agent: claude, prompt: \"{{ item }}\", for_each: \"{{ inputs.lista }}\", max_items: 5}\n",
    );
    let mut request = s.request("laco-cancela");
    request.inputs.insert("lista".into(), "[\"a\", \"b\"]".into());
    let run = s.mgr.run_workflow(request).unwrap().id;
    assert_eq!(s.row(run, "doc").status, WorkflowStepStatus::Running);
    assert_eq!(s.row(run, "doc[0]").status, WorkflowStepStatus::Running);
    s.mgr.cancel_workflow_run(run).unwrap();
    assert_eq!(s.row(run, "doc").status, WorkflowStepStatus::Cancelled, "pai do laço não pode ficar preso em running");
    assert!(s.row(run, "doc").finished_at.is_some());

    // Passo aguardando backoff de retry (tarefa anterior já assentada): cancelar fecha o passo.
    s.global(
        "retry-cancela",
        "steps:\n  - {id: a, agent: claude, prompt: um, retry: {max: 2, wait: 60s}}\n",
    );
    let run = s.start("retry-cancela");
    let mut task = s.task(run, "a");
    task.failure = Some(crate::model::FailureKind::Network);
    s.settle(&mut task, TaskStatus::Failed, "rede caiu");
    assert_eq!((s.row(run, "a").status, s.row(run, "a").attempt), (WorkflowStepStatus::Running, 1));
    s.mgr.cancel_workflow_run(run).unwrap();
    assert_eq!(s.row(run, "a").status, WorkflowStepStatus::Cancelled, "passo em backoff de retry é cancelado");
    assert!(s.row(run, "a").finished_at.is_some());
}

#[tokio::test(flavor = "multi_thread")]
async fn laco_com_on_error_continue_e_item_em_retry_nao_trava() {
    let s = Scene::new();
    s.global(
        "laco-continue",
        "inputs:\n  - {id: lista}\nsteps:\n  - id: doc\n    agent: claude\n    prompt: \"{{ item }}\"\n    for_each: \"{{ inputs.lista }}\"\n    max_items: 5\n    parallel: 2\n    on_item_error: fail\n    on_error: continue\n    retry: {max: 2, wait: 60s}\n  - id: depois\n    agent: claude\n    needs: [doc]\n    when: \"failed('doc')\"\n    prompt: recuperou\n",
    );
    let mut request = s.request("laco-continue");
    request.inputs.insert("lista".into(), "[\"a\", \"b\"]".into());
    let run = s.mgr.run_workflow(request).unwrap().id;
    // Item 1 entra em backoff de retry (tarefa dele já assentou).
    let mut t1 = s.task(run, "doc[1]");
    t1.failure = Some(crate::model::FailureKind::Network);
    s.settle(&mut t1, TaskStatus::Failed, "rede caiu");
    assert_eq!((s.row(run, "doc[1]").status, s.row(run, "doc[1]").attempt), (WorkflowStepStatus::Running, 1));
    // Item 0 falha em definitivo (sem causa de retry): o passo `doc` falha, cancela `doc[1]` e libera `depois`.
    s.finish(run, "doc[0]", TaskStatus::Failed, "erro definitivo");
    assert_eq!(s.row(run, "doc").status, WorkflowStepStatus::Failed);
    assert_eq!(s.row(run, "doc[1]").status, WorkflowStepStatus::Cancelled);
    assert_eq!(s.row(run, "depois").status, WorkflowStepStatus::Running);
    s.finish(run, "depois", TaskStatus::Completed, "ok");
    assert_eq!(s.status(run), WorkflowRunStatus::Succeeded);
}

#[tokio::test(flavor = "multi_thread")]
async fn reconcile_nao_reabre_tentativa_de_tarefa_retomada_sem_client_ref() {
    let s = Scene::new();
    s.global(
        "reconcile-retry",
        "steps:\n  - {id: a, agent: claude, prompt: um, retry: {max: 2, wait: 60s}}\n",
    );
    let run = s.start("reconcile-retry");
    // Simula a tarefa de tentativa 1 retomada por `self.retry` (que não tem `client_ref`) e já concluída no banco.
    let old_task = s.task(run, "a");
    let retried = s.mgr.retry(old_task.id).unwrap();
    assert!(retried.client_ref.is_none());
    let mut done = retried.clone();
    s.parked(done.id);
    done.status = TaskStatus::Completed;
    done.summary = Some("terminou bem".into());
    done.finished_at = Some(Utc::now());
    s.mgr.inner.store.save_task(&done).unwrap();

    let mut row = s.row(run, "a");
    row.attempt = 1;
    row.task = Some(done.id);
    row.status = WorkflowStepStatus::Running;
    s.mgr.inner.store.save_workflow_step(&row).unwrap();

    assert_eq!(s.mgr.reconcile_workflows(), 1);
    assert_eq!(s.row(run, "a").status, WorkflowStepStatus::Succeeded);
    assert_eq!(s.row(run, "a").output.as_deref(), Some("terminou bem"));
    assert_eq!(s.status(run), WorkflowRunStatus::Succeeded);
}

#[tokio::test(flavor = "multi_thread")]
async fn passo_follow_apos_worktree_pulado_roda_na_pasta_do_projeto() {
    let s = Scene::new();
    // Pasta do projeto não é repositório git: se `b` tentasse abrir worktree própria, falharia.
    s.global(
        "follow-skip",
        "inputs:\n  - {id: isolar, type: bool, default: false}\nsteps:\n  - {id: a, agent: claude, prompt: um, worktree: true, when: \"inputs.isolar == 'true'\"}\n  - {id: b, agent: claude, prompt: dois, needs: [a], when: \"skipped('a') or succeeded('a')\"}\n",
    );
    let run = s.start("follow-skip");
    assert_eq!(s.row(run, "a").status, WorkflowStepStatus::Skipped);
    assert_eq!(s.row(run, "b").status, WorkflowStepStatus::Running);
    let b = s.task(run, "b");
    assert!(b.worktree.is_none(), "sem trabalho isolado antes, não abre worktree");
    assert_eq!(b.spec.cwd, s.mgr.project(s.project).unwrap().path);
    s.finish(run, "b", TaskStatus::Completed, "ok");
    assert_eq!(s.status(run), WorkflowRunStatus::Succeeded);
}

#[tokio::test(flavor = "multi_thread")]
async fn comando_em_worktree_marca_em_uso_e_recusa_passo_pulado() {
    let s = Scene::new();
    let port = Arc::new(Port::default());
    s.mgr.set_workflow_steps(port.clone());

    // Caso 1: `worktree: a` com `a` pulado não cai silenciosamente na pasta do projeto.
    s.global(
        "cmd-skip",
        "steps:\n  - {id: a, agent: claude, prompt: um, worktree: true, when: \"false\"}\n  - {id: c, run: [ls], worktree: a, needs: [a], when: \"skipped('a')\", effects: {}}\n",
    );
    let run = s.start("cmd-skip");
    assert_eq!(s.status(run), WorkflowRunStatus::Failed);
    assert!(s.row(run, "c").error.unwrap().contains("não deixou uma worktree"));

    // Caso 2: `command` rodando na worktree de `a` grava `worktrees` e protege a worktree via `check_no_step`.
    let repo = git2::Repository::init(s.dir.path().join("projeto")).unwrap();
    std::fs::write(s.dir.path().join("projeto/f.txt"), "base").unwrap();
    let mut index = repo.index().unwrap();
    index.add_path(std::path::Path::new("f.txt")).unwrap();
    index.write().unwrap();
    let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
    let sig = git2::Signature::now("t", "t@t").unwrap();
    repo.commit(Some("HEAD"), &sig, &sig, "init", &tree, &[]).unwrap();

    s.global(
        "cmd-hold",
        "steps:\n  - {id: a, agent: claude, prompt: um, worktree: true}\n  - {id: c, run: [ls], worktree: a, effects: {}}\n",
    );
    let run = s.start("cmd-hold");
    let task_a = s.task(run, "a");
    assert!(task_a.worktree.is_some());
    // Com a tarefa `a` ainda em `running` (pausada), `c` espera (`Ready::Busy`) e já marca a worktree em uso.
    s.finish(run, "a", TaskStatus::Completed, "ok");
    assert_eq!(s.row(run, "c").status, WorkflowStepStatus::Pending, "espera a worktree desocupar");
    assert_eq!(s.row(run, "c").worktrees, vec![task_a.id]);
    assert!(
        matches!(s.mgr.check_no_step(task_a.id), Err(ManagerError::Conflict(_))),
        "worktree protegida enquanto o comando espera ou roda nela"
    );
    // Solta o runner de `a`: `c` abre e segue protegendo a worktree até terminar.
    s.mgr.inner.running.lock().unwrap().remove(&task_a.id);
    s.mgr.advance(run);
    assert_eq!(s.row(run, "c").status, WorkflowStepStatus::Running);
    assert_eq!(s.row(run, "c").worktrees, vec![task_a.id]);
    assert!(matches!(s.mgr.check_no_step(task_a.id), Err(ManagerError::Conflict(_))));
    let reply = workflows::call::CommandReply { exit_code: Some(0), stdout: "ok".into(), stderr: String::new() };
    s.mgr.workflow_step_finished(run, "c", 0, ExternalResult::Command(reply));
    assert_eq!(s.status(run), WorkflowRunStatus::Succeeded);
    assert!(s.mgr.check_no_step(task_a.id).is_ok());
}

/// O item que perguntava parou com o laço: ninguém espera a pessoa, e o prazo volta a valer.
#[tokio::test(flavor = "multi_thread")]
async fn laco_que_falha_com_um_item_perguntando_religa_o_prazo() {
    let s = Scene::new();
    s.global(
        "laco",
        "limits: {max_duration: 1h}\ninputs:\n  - {id: lista}\nsteps:\n  - {id: l, agent: claude, prompt: \"{{ item }}\", for_each: \"{{ inputs.lista }}\", max_items: 2, parallel: 2, on_error: continue}\n  - {id: c, agent: claude, prompt: segue, when: \"failed('l')\"}\n",
    );
    let mut request = s.request("laco");
    request.inputs = HashMap::from([("lista".to_owned(), "um\ndois".into())]);
    let run = s.mgr.run_workflow(request).unwrap().id;
    let waiting = || s.mgr.workflow_run(run).unwrap().run.waiting_since;
    let mut asks = s.task(run, "l[0]");
    asks.asking = true;
    s.settle(&mut asks, TaskStatus::Completed, "qual cor?");
    assert!(waiting().is_some());
    s.finish(run, "l[1]", TaskStatus::Failed, "quebrou");
    assert_eq!((s.row(run, "l").status, waiting()), (WorkflowStepStatus::Failed, None));
}

/// O trabalho recusado na revisão não passa adiante: o passo falhou, e as saídas dele não valem.
#[tokio::test(flavor = "multi_thread")]
async fn revisao_recusada_com_on_error_continue_nao_passa_as_saidas_adiante() {
    let s = Scene::new();
    s.global(
        "revisao",
        "steps:\n  - {id: a, agent: claude, prompt: x, on_error: continue, output: {format: json}, outputs: {nota: {type: number}}, review: {confirm: true}}\n  - {id: b, agent: claude, needs: [a], when: \"exists(steps.a.outputs.nota)\", prompt: \"nota {{ steps.a.outputs.nota }}\"}\n",
    );
    let run = s.start("revisao");
    s.finish(run, "a", TaskStatus::Completed, "{\"nota\": 9}");
    s.mgr.answer_workflow(run, "a", ConfirmAnswer::Reject(None)).unwrap();
    assert_eq!(s.row(run, "a").status, WorkflowStepStatus::Failed);
    assert_eq!(s.row(run, "b").status, WorkflowStepStatus::Skipped, "a nota recusada não existe para os outros passos");
}
