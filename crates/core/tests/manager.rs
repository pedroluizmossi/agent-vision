use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;

use av_core::{
    AgentKind, Autonomy, BusMessage, ChatKind, EventKind, Manager, ProjectScope, Store, TaskFilter, TaskSpec,
    TaskStatus,
};
use uuid::Uuid;

/// Cria um executável que imita `claude -p --output-format stream-json`.
fn fake_claude(body: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("av-test-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    av_fake_cli::sh(&dir.join("claude"), body)
}

/// Apaga a pasta do teste no fim. No Windows, a pasta em que um processo cancelado ainda está saindo não se
/// apaga; não é isso que os testes conferem, e a pasta fica no temporário.
fn cleanup(dir: impl AsRef<std::path::Path>) {
    let _ = std::fs::remove_dir_all(dir);
}

/// Reabre o banco de um daemon encerrado. O `Runner` e as tarefas de fundo ainda seguram a trava por um instante
/// depois do `drop` (no Windows, mais demorado): tenta de novo até 5 s.
async fn reopen(db: &std::path::Path) -> Store {
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            match Store::open(db) {
                Ok(store) => break store,
                Err(_) => tokio::time::sleep(Duration::from_millis(20)).await,
            }
        }
    })
    .await
    .expect("o banco não foi solto")
}

fn manager(bin: PathBuf) -> Manager {
    let bins = HashMap::from([(AgentKind::ClaudeCode, bin)]);
    Manager::with_binaries(Store::in_memory().unwrap(), bins).unwrap()
}

fn spec() -> TaskSpec {
    TaskSpec {
        base_branch: None,
        shared_dirs: Vec::new(),
        panels: false,
        agent: AgentKind::ClaudeCode,
        prompt: "diga oi".into(),
        cwd: std::env::temp_dir().display().to_string(),
        role: Some("tester".into()),
        model: None,
        effort: None,
        autonomy: Autonomy::ReadOnly,
        isolated: false,
        source: None,
        related: Vec::new(),
        preset_id: None,
        instructions: None,
        delegates_to: None,
        after: None,
        start_at: None,
        repeat_daily: false,
        auto_retry: 0,
        review_with: None,
        review_of: None,
        criteria: Vec::new(),
        timeout_secs: None,
        chat: false,
        chat_kind: Default::default(),
        mcp_servers: Vec::new(),
        plugin_tools: Vec::new(),
        connections: None,
        skills: None,
        account: None,
        chosen_by: None,
    }
}

fn all() -> TaskFilter {
    TaskFilter::default()
}

async fn wait_terminal(mgr: &Manager, id: Uuid) -> av_core::Task {
    let mut rx = mgr.subscribe();
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let task = mgr.get_task(id).unwrap();
            if task.status.is_settled() {
                return task;
            }
            let _ = rx.recv().await;
        }
    })
    .await
    .expect("tarefa não terminou a tempo")
}

#[tokio::test]
async fn comecar_agora_recusa_quem_espera_as_dependencias_do_item() {
    use av_core::work::{WorkFields, WorkKind};
    let root = tempfile::tempdir().unwrap();
    let mgr = manager(fake_claude("cat >/dev/null"));
    let project = mgr.add_project(root.path().to_str().unwrap(), None).unwrap();
    let create = |title: &str, dependencies| mgr.create_work_item(project.id, WorkKind::Task, WorkFields {
        title: title.into(), criteria: vec!["Feito".into()], dependencies, ..Default::default()
    }).unwrap();
    let base = create("Base", Vec::new());
    let next = create("Seguinte", vec![base.id]);
    let options = av_core::SubmitOptions { work_id: Some(next.id), ..Default::default() };
    let task = mgr.submit_with(TaskSpec { cwd: project.path.clone(), ..spec() }, options).unwrap().0;
    tokio::time::timeout(Duration::from_secs(5), async {
        while mgr.get_task(task.id).unwrap().waiting != Some(av_core::WaitReason::Dependency) {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();

    let error = mgr.start_now(task.id).unwrap_err();
    assert!(matches!(error, av_core::ManagerError::Conflict(_)), "{error}");
    mgr.cancel(task.id).unwrap();
    wait_terminal(&mgr, task.id).await;
}

#[tokio::test]
async fn trabalho_planejado_espera_uma_declaracao_em_turno_bem_sucedido() {
    use av_core::work::{WorkFields, WorkKind, WorkStatus};
    let root = tempfile::tempdir().unwrap();
    let mgr = manager(fake_claude(
        r#"while [ ! -f liberar ]; do sleep 0.02; done
echo '{"type":"system","subtype":"init","session_id":"sessao","model":"fake"}'
if [ -f falhar ]; then exit 3; fi
echo '{"type":"result","subtype":"success","result":"resposta"}'"#,
    ));
    let project = mgr.add_project(root.path().to_str().unwrap(), None).unwrap();
    let item = mgr.create_work_item(project.id, WorkKind::Task, WorkFields {
        title: "Entrega".into(), criteria: vec!["Teste passou".into()], ..Default::default()
    }).unwrap();
    let execute = || mgr.submit_with(
        TaskSpec { cwd: project.path.clone(), ..spec() },
        av_core::SubmitOptions { work_id: Some(item.id), ..Default::default() },
    ).unwrap().0;
    let wait_running = |id| {
        let mgr = mgr.clone();
        async move {
            tokio::time::timeout(Duration::from_secs(2), async {
                while mgr.get_task(id).unwrap().status != TaskStatus::Running {
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            }).await.unwrap();
        }
    };
    let open = execute();
    std::fs::write(root.path().join("liberar"), "").unwrap();
    assert_eq!(wait_terminal(&mgr, open.id).await.status, TaskStatus::Completed);
    assert_eq!(mgr.work_item(project.id, item.id).unwrap().status, WorkStatus::InProgress);

    std::fs::remove_file(root.path().join("liberar")).unwrap();
    std::fs::write(root.path().join("falhar"), "").unwrap();
    let failed = mgr.retry(open.id).unwrap();
    wait_running(failed.id).await;
    let token = mgr.issue_task_token_for_tests(failed.id);
    mgr.report_work(failed.id, &token, None, Some(vec!["resultado do teste".into()])).unwrap();
    std::fs::write(root.path().join("liberar"), "").unwrap();
    assert_eq!(wait_terminal(&mgr, failed.id).await.status, TaskStatus::Failed);
    assert_ne!(mgr.work_item(project.id, item.id).unwrap().status, WorkStatus::Accepted);

    std::fs::remove_file(root.path().join("liberar")).unwrap();
    std::fs::remove_file(root.path().join("falhar")).unwrap();
    let success = mgr.retry(failed.id).unwrap();
    wait_running(success.id).await;
    assert!(mgr.report_work(failed.id, &token, None, Some(vec!["declaração atrasada".into()])).is_err());
    let token = mgr.issue_task_token_for_tests(success.id);
    mgr.report_work(success.id, &token, None, Some(vec!["teste passou".into()])).unwrap();
    // A nota da própria execução depois da declaração não a descarta.
    mgr.report_work(success.id, &token, Some(("resumo do que fiz".into(), false)), None).unwrap();
    std::fs::write(root.path().join("liberar"), "").unwrap();
    assert_eq!(wait_terminal(&mgr, success.id).await.status, TaskStatus::Completed);
    let accepted = mgr.work_item(project.id, item.id).unwrap();
    assert_eq!(accepted.status, WorkStatus::Accepted);
    assert_eq!(accepted.evidence, ["teste passou"]);
    assert_eq!(accepted.execution_id, Some(success.id));
    assert_eq!(mgr.work_items(project.id).unwrap().len(), 1);
}

#[tokio::test]
async fn coordenadora_da_feature_delega_as_tarefas_e_o_pai_acompanha_os_filhos() {
    use av_core::work::{WorkAction, WorkFields, WorkKind, WorkStatus};
    let dir = git_project();
    // Cada execução espera o `liberar` da própria pasta: a raiz para a coordenadora, a worktree para as subtarefas.
    let mgr = manager(fake_claude(
        r#"while [ ! -f liberar ]; do sleep 0.02; done
echo '{"type":"system","subtype":"init","session_id":"sessao","model":"fake"}'
echo '{"type":"result","subtype":"success","result":"ok"}'"#,
    ));
    let project = mgr.add_project(dir.to_str().unwrap(), None).unwrap();
    let new = |kind, title: &str, parent, dependencies| mgr.create_work_item(project.id, kind, WorkFields {
        title: title.into(), parent_id: parent, dependencies, criteria: vec!["feito".into()], ..Default::default()
    }).unwrap();
    let feature = new(WorkKind::Feature, "Feature", None, vec![]);
    let first = new(WorkKind::Task, "Primeira", Some(feature.id), vec![]);
    let second = new(WorkKind::Task, "Segunda", Some(feature.id), vec![first.id]);
    let status = |id| mgr.work_item(project.id, id).unwrap().status;
    let running = |id| {
        let mgr = mgr.clone();
        async move {
            tokio::time::timeout(Duration::from_secs(5), async {
                while mgr.get_task(id).unwrap().status != TaskStatus::Running { tokio::time::sleep(Duration::from_millis(10)).await; }
            }).await.unwrap();
        }
    };
    let feature = mgr.work_item(project.id, feature.id).unwrap();
    let lead = mgr.submit_with(
        TaskSpec { cwd: project.path.clone(), autonomy: Autonomy::Full, ..spec() },
        av_core::SubmitOptions { work_id: Some(feature.id), ..Default::default() },
    ).unwrap().0;
    running(lead.id).await;
    assert_eq!(status(feature.id), WorkStatus::InProgress);
    let to = |item: Uuid| av_core::Delegation { work_item: Some(item), isolated: Some(true), ..delegation("implemente") };
    assert!(mgr.delegate(lead.id, to(second.id)).is_err(), "a segunda depende da primeira, ainda sem aceite");

    // Cada tarefa delegada responde pelo próprio item e o aceite libera a seguinte.
    for item in [first.id, second.id] {
        let child = mgr.delegate(lead.id, to(item)).unwrap();
        assert_eq!(mgr.work_item(project.id, item).unwrap().execution_id, Some(child.id));
        running(child.id).await;
        let child = mgr.get_task(child.id).unwrap();
        let token = mgr.issue_task_token_for_tests(child.id);
        mgr.report_work(child.id, &token, None, Some(vec!["teste passou".into()])).unwrap();
        std::fs::write(PathBuf::from(&child.worktree.as_ref().unwrap().dir).join("liberar"), "").unwrap();
        assert_eq!(wait_terminal(&mgr, child.id).await.status, TaskStatus::Review);
        assert_eq!(status(item), WorkStatus::Accepted);
    }
    // A coordenadora ainda roda: é ela quem leva a feature à revisão, no fim do turno.
    assert_eq!(status(feature.id), WorkStatus::InProgress);
    std::fs::write(dir.join("liberar"), "").unwrap();
    assert_eq!(wait_terminal(&mgr, lead.id).await.status, TaskStatus::Completed);
    assert_eq!(status(feature.id), WorkStatus::InReview);

    // Reabrir uma tarefa tira a feature da revisão.
    mgr.transition_work_item(project.id, second.id, WorkAction::Reopen, false).unwrap();
    assert_eq!(status(feature.id), WorkStatus::InProgress);
    cleanup(dir);
}

/// Coordenadora rodando numa feature do projeto git `dir`; cada execução espera o `liberar` da própria pasta.
async fn coordinating(dir: &std::path::Path, review: bool, titles: &[&str]) -> (Manager, Uuid, Uuid, Vec<Uuid>, av_core::Task) {
    use av_core::work::{WorkFields, WorkKind};
    let mgr = manager(fake_claude(
        r#"while [ ! -f liberar ]; do sleep 0.02; done
echo '{"type":"system","subtype":"init","session_id":"sessao","model":"fake"}'
echo '{"type":"result","subtype":"success","result":"ok"}'"#,
    ));
    let project = mgr.add_project(dir.to_str().unwrap(), None).unwrap();
    let feature = mgr.create_work_item(project.id, WorkKind::Feature, WorkFields { title: "Feature".into(), ..Default::default() }).unwrap();
    let tasks = titles.iter().map(|title| mgr.create_work_item(project.id, WorkKind::Task, WorkFields {
        title: (*title).into(), parent_id: Some(feature.id), criteria: vec!["feito".into()], review_required: review, ..Default::default()
    }).unwrap().id).collect();
    let lead = mgr.submit_with(
        TaskSpec { cwd: project.path.clone(), autonomy: Autonomy::Full, ..spec() },
        av_core::SubmitOptions { work_id: Some(feature.id), ..Default::default() },
    ).unwrap().0;
    running(&mgr, lead.id).await;
    (mgr, project.id, feature.id, tasks, lead)
}

async fn running(mgr: &Manager, id: Uuid) {
    tokio::time::timeout(Duration::from_secs(5), async {
        while mgr.get_task(id).unwrap().status != TaskStatus::Running { tokio::time::sleep(Duration::from_millis(10)).await; }
    }).await.unwrap();
}

/// Delega a tarefa `item`, declara a entrega e solta a subtarefa.
async fn deliver(mgr: &Manager, lead: Uuid, item: Uuid) -> av_core::Task {
    let child = mgr.delegate(lead, av_core::Delegation { work_item: Some(item), isolated: Some(true), ..delegation("implemente") }).unwrap();
    running(mgr, child.id).await;
    let child = mgr.get_task(child.id).unwrap();
    let token = mgr.issue_task_token_for_tests(child.id);
    mgr.report_work(child.id, &token, None, Some(vec!["teste passou".into()])).unwrap();
    std::fs::write(PathBuf::from(&child.worktree.as_ref().unwrap().dir).join("liberar"), "").unwrap();
    assert_eq!(wait_terminal(mgr, child.id).await.status, TaskStatus::Review);
    mgr.get_task(child.id).unwrap()
}

/// O diagnóstico vem antes de qualquer mudança e quem libera o conserto é o usuário, mesmo sob coordenadora.
#[tokio::test]
async fn diagnostico_recusa_arquivo_alterado_e_so_o_usuario_libera() {
    use av_core::work::{WorkFields, WorkStatus};
    let dir = git_project();
    let (mgr, project, _feature, tasks, lead) = coordinating(&dir, false, &["Defeito"]).await;
    let fields = mgr.work_item(project, tasks[0]).unwrap().fields;
    mgr.update_work_item(project, tasks[0], WorkFields { diagnose_first: true, ..fields }).unwrap();
    let child = mgr.delegate(lead.id, av_core::Delegation { work_item: Some(tasks[0]), isolated: Some(true), ..delegation("diagnostique") }).unwrap();
    running(&mgr, child.id).await;
    let child = mgr.get_task(child.id).unwrap();
    let wt = PathBuf::from(&child.worktree.as_ref().unwrap().dir);
    let token = mgr.issue_task_token_for_tests(child.id);
    let item = || mgr.work_item(project, tasks[0]).unwrap();

    std::fs::write(wt.join("mudanca"), "x").unwrap();
    assert!(mgr.report_diagnosis(child.id, &token, "causa".into()).unwrap_err().to_string().contains("alterados"));
    std::fs::remove_file(wt.join("mudanca")).unwrap();
    mgr.report_diagnosis(child.id, &token, "Causa em a.rs:1.".into()).unwrap();
    assert!(item().diagnosis_held);

    // O arquivo que solta a CLI falsa é uma mudança depois do diagnóstico: o fim do turno avisa o usuário.
    std::fs::write(wt.join("liberar"), "").unwrap();
    let child = wait_terminal(&mgr, child.id).await;
    let waiting = item();
    assert_eq!(waiting.status, WorkStatus::Waiting);
    assert!(waiting.note.unwrap().contains("alterou arquivos"));

    let refused = mgr.send_to_child(lead.id, &child, "pode consertar".into()).unwrap_err().to_string();
    assert!(refused.contains("liberação do usuário"), "{refused}");
    assert!(item().diagnosis_held, "a coordenadora não libera");
    mgr.send_message(child.id, "pode consertar".into()).unwrap();
    wait_terminal(&mgr, child.id).await;
    let released = item();
    assert!(!released.diagnosis_held && released.diagnosis.is_some());
}

#[tokio::test]
async fn coordenadora_devolve_tarefa_aceita_e_mesclada_numa_nova_tentativa() {
    use av_core::work::WorkStatus;
    let dir = git_project();
    let (mgr, project, feature, tasks, lead) = coordinating(&dir, false, &["Regras"]).await;
    let child = deliver(&mgr, lead.id, tasks[0]).await;
    assert_eq!(mgr.work_item(project, tasks[0]).unwrap().status, WorkStatus::Accepted, "sem revisão exigida, aceita sozinha");
    // O sinal da primeira tentativa não pode liberar a coordenadora nem a próxima worktree no merge.
    let dir_filha = PathBuf::from(&child.worktree.as_ref().unwrap().dir);
    std::fs::rename(dir_filha.join("liberar"), dir_filha.join("entrega")).unwrap();
    let child = mgr.merge_worktree(child.id).await.unwrap();

    let again = mgr.send_to_child(lead.id, &child, "títulos parecidos também contam como duplicados".into()).unwrap();
    assert_ne!(again.id, child.id, "a worktree foi mesclada: nova tentativa");
    assert_eq!(again.retry_of, Some(child.id));
    assert_eq!(again.parent_id, Some(lead.id));
    assert!(again.spec.prompt.contains("títulos parecidos"));
    let item = mgr.work_item(project, tasks[0]).unwrap();
    assert_eq!((item.status, item.execution_id), (WorkStatus::InProgress, Some(again.id)));
    assert!(item.note.unwrap().starts_with("Devolvido pela coordenadora"));
    assert_eq!(mgr.work_item(project, feature).unwrap().status, WorkStatus::InProgress);
    running(&mgr, again.id).await;
    let retry = mgr.get_task(again.id).unwrap();
    std::fs::write(PathBuf::from(&retry.worktree.as_ref().unwrap().dir).join("liberar"), "").unwrap();
    std::fs::write(dir.join("liberar"), "").unwrap();
    wait_terminal(&mgr, again.id).await;
    wait_terminal(&mgr, lead.id).await;
    cleanup(dir);
}

/// Coordenação sem worktree própria: o merge leva a entrega à pasta do projeto e cumpre a integração exigida.
#[tokio::test]
async fn integracao_exigida_se_cumpre_no_merge_e_libera_a_dependente() {
    use av_core::work::{WorkAcceptor, WorkFields, WorkStatus};
    let dir = git_project();
    let (mgr, project, _, tasks, lead) = coordinating(&dir, false, &["Base", "Seguinte"]).await;
    let edit = |id, change: &dyn Fn(&mut WorkFields)| {
        let mut fields = mgr.work_item(project, id).unwrap().fields;
        change(&mut fields);
        mgr.update_work_item(project, id, fields).unwrap();
    };
    edit(tasks[0], &|f| f.integration_required = true);
    edit(tasks[1], &|f| f.dependencies = vec![tasks[0]]);
    let next = || mgr.delegate(lead.id, av_core::Delegation { work_item: Some(tasks[1]), isolated: Some(true), ..delegation("siga") });

    let child = deliver(&mgr, lead.id, tasks[0]).await;
    let delivered = mgr.work_item(project, tasks[0]).unwrap();
    assert_eq!((delivered.status, delivered.integrated), (WorkStatus::InReview, false), "falta integrar");
    assert!(next().is_err());
    // O sinal da primeira não pode soltar a coordenadora nem a próxima.
    let dir_filha = PathBuf::from(&child.worktree.as_ref().unwrap().dir);
    std::fs::rename(dir_filha.join("liberar"), dir_filha.join("entrega")).unwrap();
    mgr.merge_worktree(child.id).await.unwrap();
    let accepted = mgr.work_item(project, tasks[0]).unwrap();
    assert_eq!((accepted.status, accepted.accepted_by), (WorkStatus::Accepted, Some(WorkAcceptor::Auto)));
    let next = next().unwrap();
    running(&mgr, next.id).await;
    let next = mgr.get_task(next.id).unwrap();
    std::fs::write(PathBuf::from(&next.worktree.as_ref().unwrap().dir).join("liberar"), "").unwrap();
    std::fs::write(dir.join("liberar"), "").unwrap();
    wait_terminal(&mgr, next.id).await;
    wait_terminal(&mgr, lead.id).await;
    cleanup(dir);
}

#[tokio::test]
async fn coordenadora_devolve_tarefa_em_revisao_mas_nao_desfaz_aceite_do_usuario() {
    use av_core::work::{WorkAction, WorkStatus};
    let dir = git_project();
    let (mgr, project, _, tasks, lead) = coordinating(&dir, true, &["Primeira", "Segunda"]).await;
    let first = deliver(&mgr, lead.id, tasks[0]).await;
    let second = deliver(&mgr, lead.id, tasks[1]).await;
    assert_eq!(mgr.work_item(project, tasks[0]).unwrap().status, WorkStatus::InReview);

    // Em revisão, com a worktree ativa: a mesma conversa continua.
    let resumed = mgr.send_to_child(lead.id, &first, "ajuste".into()).unwrap();
    assert_eq!(resumed.id, first.id);
    assert_eq!(mgr.work_item(project, tasks[0]).unwrap().status, WorkStatus::InProgress);
    wait_terminal(&mgr, first.id).await;

    mgr.transition_work_item(project, tasks[1], WorkAction::Accept, false).unwrap();
    assert!(mgr.send_to_child(lead.id, &second, "ajuste".into()).is_err(), "aceite do usuário só ele desfaz");
    assert_eq!(mgr.work_item(project, tasks[1]).unwrap().status, WorkStatus::Accepted);
    std::fs::write(dir.join("liberar"), "").unwrap();
    wait_terminal(&mgr, lead.id).await;
    cleanup(dir);
}

/// Um arquivo maior que o teto das saídas de ferramenta.
fn big_file() -> String {
    "0123456789\n".repeat(av_core::adapters::tool_output_chars())
}

/// Uma linha do Claude Code com um `Write` de [`big_file`].
fn write_line(id: &str) -> String {
    serde_json::json!({ "type": "assistant", "sessionId": "s1", "timestamp": "2026-11-29T10:00:00Z", "message": { "id": format!("m-{id}"), "role": "assistant", "model": "claude-opus-5-5",
        "content": [{ "type": "tool_use", "id": id, "name": "Write", "input": { "file_path": "/p/a.txt", "content": big_file() } }] } }).to_string()
}

/// A chamada `id` guarda o arquivo inteiro, sem dizer que foi encurtado (ADR 0120).
fn keeps_whole(events: &[av_core::TaskEvent], id: &str) -> bool {
    events.iter().any(|e| matches!(&e.kind, EventKind::ToolCall { id: Some(call), input, full_content: None, .. }
        if call == id && input["content"] == big_file()))
}

#[tokio::test(flavor = "multi_thread")]
async fn arquivo_grande_sai_inteiro_ao_vivo_e_no_banco() {
    let mgr = manager(fake_claude(&format!(
        "cat >/dev/null\necho '{{\"type\":\"system\",\"subtype\":\"init\",\"session_id\":\"s1\",\"model\":\"fake\"}}'\ncat <<'FIM'\n{}\nFIM\necho '{{\"type\":\"result\",\"subtype\":\"success\",\"is_error\":false,\"result\":\"ok\"}}'",
        write_line("grande"),
    )));
    let mut bus = mgr.subscribe();
    let task = mgr.submit(spec()).unwrap();
    wait_terminal(&mgr, task.id).await;
    let mut live = Vec::new();
    while let Ok(message) = bus.try_recv() {
        if let BusMessage::TaskEvent(event) = message { live.push(event) }
    }
    assert!(keeps_whole(&live, "grande"), "no barramento");
    assert!(keeps_whole(&mgr.events(task.id, None).unwrap(), "grande"), "no banco");
}

#[tokio::test(flavor = "multi_thread")]
async fn terminal_da_tarefa_abre_um_turno_e_soma_o_uso_da_sessao() {
    let root = std::env::temp_dir().join(format!("av-terminal-turno-{}", Uuid::new_v4()));
    let home = root.join(".claude");
    let sessions = home.join("projects").join("-proj");
    std::fs::create_dir_all(&sessions).unwrap();
    let mgr = manager(fake_claude(
        r#"cat >/dev/null
echo '{"type":"system","subtype":"init","session_id":"s1","model":"fake"}'
echo '{"type":"result","subtype":"success","is_error":false,"result":"ok"}'"#,
    ));
    mgr.set_session_homes(av_core::sessions::Homes { claude: vec![home], codex: root.join("codex"), omp: root.join("omp"), agy: root.join("agy") });
    let task = mgr.submit(TaskSpec { autonomy: Autonomy::Full, ..spec() }).unwrap();
    let task = wait_terminal(&mgr, task.id).await;
    assert_eq!(task.session_id.as_deref(), Some("s1"));
    // O que a sessão já tinha antes do terminal não entra no turno dele.
    let line = |id: &str, out: u64| format!(
        r#"{{"type":"assistant","timestamp":"2026-11-29T10:00:00Z","message":{{"id":"{id}","model":"claude-opus-5-5","content":[],"usage":{{"input_tokens":2,"output_tokens":{out}}}}}}}"#);
    std::fs::write(sessions.join("s1.jsonl"), format!("{}\n", line("antes", 1000))).unwrap();

    let turn = mgr.begin_terminal_turn(task.id).unwrap().expect("a tarefa tem sessão");
    drop(turn);
    let open = mgr.get_task(task.id).unwrap();
    assert_eq!((open.status, open.turns), (TaskStatus::Running, task.turns + 1));
    assert_eq!(mgr.terminal_turns(), [task.id]);
    assert!(matches!(mgr.send_message(task.id, "oi".into()), Err(av_core::ManagerError::Busy(_))), "o chat não retoma junto");
    assert!(mgr.begin_terminal_turn(task.id).is_err(), "um terminal por vez");

    let mut file = std::fs::OpenOptions::new().append(true).open(sessions.join("s1.jsonl")).unwrap();
    std::io::Write::write_all(&mut file, format!("{}\n{}\n", line("no-terminal", 10), write_line("grande")).as_bytes()).unwrap();
    mgr.end_terminal_turn(task.id, Some(0), false).await;
    let closed = mgr.get_task(task.id).unwrap();
    assert_eq!(closed.status, TaskStatus::Completed);
    assert!(mgr.terminal_turns().is_empty());
    assert!(keeps_whole(&mgr.events(task.id, None).unwrap(), "grande"));
    let opus = closed.usage_by_model.iter().find(|u| u.model == "claude-opus-5-5").expect("uso do turno do terminal");
    assert_eq!(opus.tokens.output, 10, "só o trecho escrito com o terminal aberto");
    assert!(closed.cost_usd.unwrap_or_default() >= task.cost_usd.unwrap_or_default());
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn cancelar_a_tarefa_avisa_o_terminal_aberto() {
    let root = tempfile::tempdir().unwrap();
    let mgr = manager(fake_claude(
        r#"cat >/dev/null
echo '{"type":"system","subtype":"init","session_id":"s2","model":"fake"}'
echo '{"type":"result","subtype":"success","is_error":false,"result":"ok"}'"#,
    ));
    mgr.set_session_homes(av_core::sessions::Homes { claude: vec![root.path().join(".claude")], codex: root.path().join("codex"), omp: root.path().join("omp"), agy: root.path().join("agy") });
    let task = mgr.submit(spec()).unwrap();
    wait_terminal(&mgr, task.id).await;
    let turn = mgr.begin_terminal_turn(task.id).unwrap().unwrap();
    mgr.cancel(task.id).unwrap();
    assert!(turn.cancel.await.is_ok(), "o daemon fecha o terminal");
    mgr.end_terminal_turn(task.id, Some(130), true).await;
    assert_eq!(mgr.get_task(task.id).unwrap().status, TaskStatus::Cancelled);
}

#[tokio::test(flavor = "multi_thread")]
async fn terminal_abre_turno_com_a_feature_em_revisao_sem_desfazer_o_aceite_do_usuario() {
    use av_core::work::{WorkAction, WorkStatus};
    let dir = git_project();
    let (mgr, project, feature, tasks, lead) = coordinating(&dir, false, &["Regras"]).await;
    mgr.enable_orchestration("http://127.0.0.1:7317/mcp");
    let child = deliver(&mgr, lead.id, tasks[0]).await;
    std::fs::write(dir.join("liberar"), "").unwrap();
    wait_terminal(&mgr, lead.id).await;
    let status = |id| mgr.work_item(project, id).unwrap().status;
    assert_eq!(status(feature), WorkStatus::InReview);
    let turn = mgr.begin_terminal_turn(lead.id).unwrap().expect("em revisão também abre turno");
    assert!(turn.args.iter().any(|a| a.contains(&format!("/mcp/{}", lead.id))));
    mgr.end_terminal_turn(lead.id, Some(0), false).await;
    assert_eq!(status(feature), WorkStatus::InReview);

    mgr.transition_work_item(project, feature, WorkAction::Accept, false).unwrap();
    let _turn = mgr.begin_terminal_turn(lead.id).unwrap().unwrap();
    assert!(mgr.send_to_child(lead.id, &child, "ajuste".into()).is_err());
    mgr.end_terminal_turn(lead.id, Some(0), false).await;
    assert_eq!((status(feature), status(tasks[0])), (WorkStatus::Accepted, WorkStatus::Accepted));
    cleanup(dir);
}

fn issue(number: u32) -> av_core::integrations::WorkItem {
    serde_json::from_value(serde_json::json!({
        "provider": "github", "id": number.to_string(), "title": format!("Issue {number}"), "kind": null, "state": "open",
        "url": format!("https://github.com/o/r/issues/{number}"), "labels": [], "assignees": [], "updated_at": null,
        "body": null, "comments": [],
    })).unwrap()
}

#[tokio::test]
async fn execucao_de_item_vinculado_leva_a_origem() {
    use av_core::work::WorkKind;
    let dir = git_project();
    let (mgr, project, feature, tasks, lead) = coordinating(&dir, false, &["Sem vínculo"]).await;
    let source = |task: &av_core::Task| task.spec.source.clone().map(|s| (s.id, s.title, s.url));
    assert_eq!(source(&lead), None, "item sem vínculo não tem origem");
    let linked = mgr.import_work_item(project, WorkKind::Task, Some(feature), &issue(7), None).unwrap();
    let expected = |n: u32, title: &str| Some((n.to_string(), title.to_owned(), format!("https://github.com/o/r/issues/{n}")));

    // Subtarefa com item: a origem do próprio item. Sem vínculo, a herdada do pai (aqui, nenhuma).
    let to = |item: Uuid| av_core::Delegation { work_item: Some(item), isolated: Some(true), ..delegation("implemente") };
    let child = mgr.delegate(lead.id, to(linked.id)).unwrap();
    assert_eq!(source(&child), expected(7, "Issue 7"));
    assert_eq!(source(&mgr.delegate(lead.id, to(tasks[0])).unwrap()), None);

    // Avulsa vinculada, e a escolha explícita de quem envia vale mais.
    let alone = mgr.import_work_item(project, WorkKind::Task, None, &issue(8), None).unwrap();
    let path = dir.to_str().unwrap().to_owned();
    let send = |source| mgr.submit_with(
        TaskSpec { cwd: path.clone(), source, ..spec() },
        av_core::SubmitOptions { work_id: Some(alone.id), ..Default::default() },
    ).unwrap().0;
    std::fs::write(dir.join("liberar"), "").unwrap();
    let first = send(None);
    assert_eq!(source(&first), expected(8, "Issue 8"));
    wait_terminal(&mgr, first.id).await;
    let again = mgr.retry(first.id).unwrap();
    assert_eq!(source(&again), expected(8, "Issue 8"));
    wait_terminal(&mgr, again.id).await;
    let chosen = av_core::model::WorkItemRef {
        provider: "github".parse().unwrap(), id: "99".into(), title: "Outra".into(), url: "https://github.com/o/r/issues/99".into(),
    };
    let explicit = send(Some(chosen));
    assert_eq!(source(&explicit), expected(99, "Outra"));
    wait_terminal(&mgr, explicit.id).await;

    // Tentativa de antes do vínculo: o reenvio já leva a origem.
    let plain = mgr.create_work_item(project, WorkKind::Task, av_core::work::WorkFields { title: "Depois".into(), ..Default::default() }).unwrap();
    let before = mgr.submit_with(
        TaskSpec { cwd: path.clone(), ..spec() },
        av_core::SubmitOptions { work_id: Some(plain.id), ..Default::default() },
    ).unwrap().0;
    assert_eq!(source(&before), None);
    wait_terminal(&mgr, before.id).await;
    let link = mgr.work_external(project, alone.id).unwrap();
    mgr.set_work_external(project, alone.id, None).unwrap();
    mgr.set_work_external(project, plain.id, link).unwrap();
    let retried = mgr.retry(before.id).unwrap();
    assert_eq!(source(&retried), expected(8, "Depois"));
    wait_terminal(&mgr, retried.id).await;
    cleanup(dir);
}

#[tokio::test]
async fn responder_e_pedir_ajustes_retomam_o_item_pela_execucao() {
    use av_core::work::{WorkAction, WorkFields, WorkKind, WorkStatus};
    let dir = git_project();
    // Cada turno espera o próprio `liberar` na worktree e o consome.
    let mgr = manager(fake_claude(
        r#"while [ ! -f liberar ]; do sleep 0.02; done
rm liberar
echo trabalho >> feito.txt
echo '{"type":"system","subtype":"init","session_id":"sessao","model":"fake"}'
echo '{"type":"result","subtype":"success","result":"ok"}'"#,
    ));
    let project = mgr.add_project(dir.to_str().unwrap(), None).unwrap().id;
    let item = mgr.create_work_item(project, WorkKind::Task, WorkFields {
        title: "Entrega".into(), review_required: true, ..Default::default()
    }).unwrap().id;
    let get = || mgr.work_item(project, item).unwrap();
    let task = mgr.submit_with(
        TaskSpec { cwd: dir.to_str().unwrap().into(), isolated: true, autonomy: Autonomy::Full, ..spec() },
        av_core::SubmitOptions { work_id: Some(item), ..Default::default() },
    ).unwrap().0;
    let worktree = PathBuf::from(&task.worktree.as_ref().unwrap().dir);
    let end_turn = || async {
        std::fs::write(worktree.join("liberar"), "").unwrap();
        wait_terminal(&mgr, task.id).await;
    };
    let token = || mgr.issue_task_token_for_tests(task.id);

    // Responder: em espera, a mensagem reabre o turno, o item volta a andar e a nota some.
    running(&mgr, task.id).await;
    mgr.report_work(task.id, &token(), Some(("qual formato?".into(), true)), None).unwrap();
    end_turn().await;
    assert_eq!((get().status, get().note.as_deref()), (WorkStatus::Waiting, Some("qual formato?")));
    mgr.send_message(task.id, "CSV".into()).unwrap();
    running(&mgr, task.id).await;
    assert_eq!((get().status, get().note), (WorkStatus::InProgress, None));
    mgr.report_work(task.id, &token(), None, Some(vec!["feito".into()])).unwrap();
    end_turn().await;
    assert_eq!(get().status, WorkStatus::InReview);

    // Em revisão a mensagem é recusada; pedir ajustes a libera.
    let refused = mgr.send_message(task.id, "ajuste".into()).unwrap_err().to_string();
    assert!(refused.contains("peça ajustes"), "{refused}");
    mgr.transition_work_item(project, item, WorkAction::RequestChanges, false).unwrap();
    mgr.send_message(task.id, "ajuste".into()).unwrap();
    running(&mgr, task.id).await;
    assert_eq!(get().status, WorkStatus::InProgress);
    mgr.report_work(task.id, &token(), None, Some(vec!["ajustado".into()])).unwrap();
    end_turn().await;
    assert_eq!((get().status, get().evidence), (WorkStatus::InReview, vec!["ajustado".to_owned()]));

    // Aceito e reaberto: a mensagem também o faz andar.
    mgr.transition_work_item(project, item, WorkAction::Accept, false).unwrap();
    let refused = mgr.send_message(task.id, "mais".into()).unwrap_err().to_string();
    assert!(refused.contains("reabra"), "{refused}");
    mgr.transition_work_item(project, item, WorkAction::Reopen, false).unwrap();
    mgr.send_message(task.id, "mais".into()).unwrap();
    running(&mgr, task.id).await;
    assert_eq!(get().status, WorkStatus::InProgress);
    end_turn().await;

    // Worktree mesclada: a recusa diz o que fazer, e o item fica como estava.
    mgr.merge_worktree(task.id).await.unwrap();
    let refused = mgr.send_message(task.id, "mais".into()).unwrap_err().to_string();
    assert!(refused.contains("abra uma nova execução do item"), "{refused}");
    assert_eq!(get().status, WorkStatus::InProgress);
    cleanup(dir);
}

#[tokio::test]
async fn subtarefa_comum_nao_recebe_item_planejado() {
    use av_core::work::{WorkFields, WorkKind};
    let root = tempfile::tempdir().unwrap();
    let mgr = manager(fake_claude(r#"while [ ! -f liberar ]; do sleep 0.02; done
echo '{"type":"result","subtype":"success","result":"ok"}'"#));
    let project = mgr.add_project(root.path().to_str().unwrap(), None).unwrap();
    let item = mgr.create_work_item(project.id, WorkKind::Task, WorkFields { title: "Entrega".into(), ..Default::default() }).unwrap();
    let parent = mgr.submit(TaskSpec { cwd: project.path.clone(), autonomy: Autonomy::Full, ..spec() }).unwrap();
    tokio::time::timeout(Duration::from_secs(5), async {
        while mgr.get_task(parent.id).unwrap().status != TaskStatus::Running { tokio::time::sleep(Duration::from_millis(10)).await; }
    }).await.unwrap();
    let err = mgr.delegate(parent.id, av_core::Delegation { work_item: Some(item.id), isolated: Some(false), ..delegation("x") });
    assert!(err.is_err(), "só quem coordena a feature delega itens planejados");
    assert_eq!(mgr.work_item(project.id, item.id).unwrap().execution_id, None);
    std::fs::write(root.path().join("liberar"), "").unwrap();
    wait_terminal(&mgr, parent.id).await;
}

#[tokio::test]
async fn feature_sem_coordenadora_vai_para_revisao_e_reabre_com_filho_novo() {
    use av_core::work::{WorkAction, WorkFields, WorkKind, WorkStatus};
    let root = tempfile::tempdir().unwrap();
    let mgr = manager(fake_claude(r#"echo '{"type":"result","subtype":"success","result":"ok"}'"#));
    let project = mgr.add_project(root.path().to_str().unwrap(), None).unwrap();
    let new = |kind, title: &str, parent| mgr.create_work_item(project.id, kind, WorkFields {
        title: title.into(), parent_id: parent, ..Default::default()
    }).unwrap();
    let feature = new(WorkKind::Feature, "Feature", None);
    let task = new(WorkKind::Task, "Tarefa", Some(feature.id));
    let status = |id| mgr.work_item(project.id, id).unwrap().status;
    mgr.transition_work_item(project.id, task.id, WorkAction::Accept, false).unwrap();
    assert_eq!(status(feature.id), WorkStatus::InReview, "todos os filhos aceitos");
    mgr.transition_work_item(project.id, feature.id, WorkAction::Accept, false).unwrap();
    assert_eq!(status(feature.id), WorkStatus::Accepted);
    new(WorkKind::Task, "Outra", Some(feature.id));
    assert_eq!(status(feature.id), WorkStatus::InProgress, "filho novo reabre o conjunto");
}

#[tokio::test]
async fn execucao_recusada_pelo_item_nao_deixa_worktree_nem_branch() {
    use av_core::work::{WorkAction, WorkFields, WorkKind};
    let dir = git_project();
    let mgr = manager(fake_claude(WRITES_FILE));
    let project = mgr.add_project(dir.to_str().unwrap(), None).unwrap();
    let item = mgr.create_work_item(project.id, WorkKind::Task, WorkFields { title: "Entrega".into(), ..Default::default() }).unwrap();
    let item = mgr.transition_work_item(project.id, item.id, WorkAction::Accept, false).unwrap();
    let err = mgr.submit_with(
        TaskSpec { cwd: project.path.clone(), isolated: true, ..spec() },
        av_core::SubmitOptions { work_id: Some(item.id), ..Default::default() },
    );
    assert!(err.is_err());
    let repo = git2::Repository::open(&dir).unwrap();
    assert_eq!(repo.branches(Some(git2::BranchType::Local)).unwrap().count(), 1, "só a main");
    assert!(repo.worktrees().unwrap().is_empty());
    cleanup(dir);
}

#[tokio::test]
async fn projeto_sem_backlog_nao_liga_as_ferramentas_de_trabalho() {
    use av_core::work::{WorkFields, WorkKind};
    let root = tempfile::tempdir().unwrap();
    let mgr = manager(fake_claude(r#"echo '{"type":"result","subtype":"success","result":"ok"}'"#));
    let project = mgr.add_project(root.path().to_str().unwrap(), None).unwrap();
    let task = mgr.submit(TaskSpec { cwd: project.path.clone(), ..spec() }).unwrap();
    wait_terminal(&mgr, task.id).await;
    assert_eq!(mgr.work_tools_scope(&task).unwrap(), None);
    mgr.create_work_item(project.id, WorkKind::Task, WorkFields { title: "Entrega".into(), ..Default::default() }).unwrap();
    assert_eq!(mgr.work_tools_scope(&task).unwrap(), Some((project.id, false)));
}

#[tokio::test]
async fn uso_do_turno_guarda_a_duracao() {
    let filter = av_core::store::HistoryFilter { source: av_core::store::HistorySource::Tasks, ..Default::default() };
    let duration = |result: &str| {
        let mgr = manager(fake_claude(&format!(
            "echo '{{\"type\":\"system\",\"subtype\":\"init\",\"session_id\":\"sess-d\",\"model\":\"fake\"}}'\nsleep 0.1\necho '{result}'"
        )));
        let filter = filter.clone();
        async move {
            let task = mgr.submit(spec()).unwrap();
            wait_terminal(&mgr, task.id).await;
            mgr.durable_usage(&filter).unwrap().iter().map(|r| r.duration_s).sum::<f64>()
        }
    };
    let reported = duration(r#"{"type":"result","subtype":"success","result":"ok","total_cost_usd":0.5,"duration_ms":1200}"#).await;
    assert_eq!(reported, 1.2, "a duração informada pela CLI");
    let measured = duration(r#"{"type":"result","subtype":"success","result":"ok","total_cost_usd":0.5}"#).await;
    assert!(measured >= 0.1, "sem duração informada, o turno medido pelo daemon: {measured}");
}

#[tokio::test]
async fn runs_task_and_records_events() {
    let bin = fake_claude(
        r#"read prompt
echo '{"type":"system","subtype":"init","session_id":"sess-1","model":"fake"}'
echo "{\"type\":\"assistant\",\"message\":{\"content\":[{\"type\":\"text\",\"text\":\"recebi: $prompt\"}]}}"
echo 'aviso qualquer' >&2
echo '{"type":"result","subtype":"success","is_error":false,"result":"ok","total_cost_usd":0.5}'"#,
    );
    let mgr = manager(bin);
    let task = mgr.submit(spec()).unwrap();
    let done = wait_terminal(&mgr, task.id).await;

    assert_eq!(done.status, TaskStatus::Completed);
    assert_eq!(done.session_id.as_deref(), Some("sess-1"));
    // Sem modelo no envio, a tarefa guarda o que a CLI disse ter usado.
    assert_eq!(done.spec.model, None);
    assert_eq!(done.model_used.as_deref(), Some("fake"));
    assert_eq!(done.summary.as_deref(), Some("ok"));
    assert_eq!(done.cost_usd, Some(0.5));
    assert_eq!(done.exit_code, Some(0));

    let events = mgr.events(task.id, None).unwrap();
    let kinds: Vec<_> = events.iter().map(|e| &e.kind).collect();
    assert!(kinds.contains(&&EventKind::Message { text: "recebi: diga oi".into() }));
    assert!(kinds.iter().any(|k| matches!(k, EventKind::Stderr { .. })));
    assert_eq!(
        kinds.last(),
        Some(&&EventKind::Status { status: TaskStatus::Completed, cancelled_by: None })
    );
    // seq é contínuo e crescente.
    assert!(events.windows(2).all(|w| w[1].seq == w[0].seq + 1));
    // `after` filtra o histórico.
    assert_eq!(mgr.events(task.id, Some(2)).unwrap().len(), events.len() - 2);
}

#[tokio::test]
async fn nonzero_exit_marks_failed() {
    let mgr = manager(fake_claude("echo 'quebrou' >&2; exit 3"));
    let task = mgr.submit(spec()).unwrap();
    let done = wait_terminal(&mgr, task.id).await;
    assert_eq!(done.status, TaskStatus::Failed);
    assert_eq!(done.exit_code, Some(3));
}

#[tokio::test]
async fn cancel_kills_process() {
    let mgr = manager(fake_claude("sleep 30"));
    let task = mgr.submit(spec()).unwrap();
    // Espera chegar em Running.
    let mut rx = mgr.subscribe();
    while mgr.get_task(task.id).unwrap().status != TaskStatus::Running {
        let _ = tokio::time::timeout(Duration::from_millis(200), rx.recv()).await;
    }
    mgr.cancel(task.id).unwrap();
    let done = wait_terminal(&mgr, task.id).await;
    assert_eq!(done.status, TaskStatus::Cancelled);
    assert!(mgr.cancel(task.id).is_err());
}

#[tokio::test]
async fn retry_creates_linked_task() {
    let mgr = manager(fake_claude("echo '{\"type\":\"result\",\"subtype\":\"success\",\"result\":\"x\"}'"));
    let first = mgr.submit(spec()).unwrap();
    wait_terminal(&mgr, first.id).await;
    let second = mgr.retry(first.id).unwrap();
    assert_eq!(second.retry_of, Some(first.id));
    assert_eq!(second.spec.prompt, first.spec.prompt);
    wait_terminal(&mgr, second.id).await;
    assert_eq!(mgr.list_tasks(10, None, &all()).unwrap().len(), 2);
}

#[tokio::test]
async fn rejects_invalid_specs() {
    let mgr = manager(fake_claude("true"));
    let mut bad = spec();
    bad.cwd = "/nao/existe/mesmo".into();
    assert!(mgr.submit(bad).is_err());
    let mut empty = spec();
    empty.prompt = "  ".into();
    assert!(mgr.submit(empty).is_err());
    let mut effort = spec();
    effort.effort = Some("high\" -x".into());
    assert!(mgr.submit(effort).is_err());
}

#[test]
fn bloqueio_no_antigravity_junta_a_familia_e_as_variantes() {
    let blocked = |id: &str| av_core::BlockedModels { models: [(AgentKind::Agy, vec![id.to_owned()])].into() };
    let family = blocked("gemini-4-neon");
    assert!(family.blocks(AgentKind::Agy, "gemini-4-neon", Some("low")) && family.blocks(AgentKind::Agy, "gemini-4-neon-high", None));
    assert!(!family.blocks(AgentKind::Agy, "gemini-helium", None));
    // Uma variante bloqueada antes de o catálogo ter a família.
    let variant = blocked("gemini-4-neon-high");
    assert!(variant.blocks(AgentKind::Agy, "gemini-4-neon", Some("high")) && variant.blocks(AgentKind::Agy, "gemini-4-neon-high", None));
    assert!(!variant.blocks(AgentKind::Agy, "gemini-4-neon", Some("low")) && !variant.blocks(AgentKind::Agy, "gemini-4-neon", None));
    // Nas outras CLIs o esforço não faz parte do id.
    let codex = av_core::BlockedModels { models: [(AgentKind::Codex, vec!["gpt-x".to_owned()])].into() };
    assert!(!codex.blocks(AgentKind::Codex, "gpt-x-high", None));
}

#[tokio::test]
async fn modelo_bloqueado_e_recusado_no_envio_e_na_troca() {
    let mgr = manager(fake_claude(r#"echo '{"type":"system","subtype":"init","session_id":"s1","model":"fake"}'
echo '{"type":"result","subtype":"success","result":"oi","session_id":"s1"}'"#));
    let blocked = av_core::BlockedModels {
        models: [(AgentKind::ClaudeCode, vec![" claude-haiku-5-5 ".into(), "claude-haiku-5-5".into()])].into(),
    };
    let saved = mgr.set_blocked_models(blocked).unwrap();
    assert_eq!(saved.models[&AgentKind::ClaudeCode], ["claude-haiku-5-5"]);

    let mut pedido = spec();
    pedido.model = Some("claude-haiku-5-5".into());
    let err = mgr.submit(pedido).unwrap_err();
    assert_eq!(err.code(), "model_blocked", "{err}");

    // Outro modelo e o padrão da CLI passam; trocar a tarefa para o bloqueado é recusado.
    let mut outro = spec();
    outro.model = Some("claude-opus-5-5".into());
    let task = mgr.submit(outro).unwrap();
    wait_terminal(&mgr, task.id).await;
    let options = av_core::MessageOptions { model: Some("claude-haiku-5-5".into()), ..Default::default() };
    let err = mgr.send_message_with(task.id, "de novo".into(), options).unwrap_err();
    assert_eq!(err.code(), "model_blocked", "{err}");
    let task = mgr.submit(spec()).unwrap();
    wait_terminal(&mgr, task.id).await;

    // Lista vazia desbloqueia.
    mgr.set_blocked_models(av_core::BlockedModels::default()).unwrap();
    let mut liberado = spec();
    liberado.model = Some("claude-haiku-5-5".into());
    assert!(mgr.submit(liberado).is_ok());
}

#[tokio::test]
async fn bus_carries_updates() {
    let mgr = manager(fake_claude("true"));
    let mut rx = mgr.subscribe();
    let task = mgr.submit(spec()).unwrap();
    let first = rx.recv().await.unwrap();
    assert!(matches!(first, BusMessage::TaskUpdated(t) if t.id == task.id));
}

#[tokio::test]
async fn send_message_resumes_the_session() {
    // Ecoa os argumentos para provar que o segundo turno usa --resume.
    let bin = fake_claude(
        r#"read prompt
echo '{"type":"system","subtype":"init","session_id":"sess-1"}'
echo "{\"type\":\"assistant\",\"message\":{\"content\":[{\"type\":\"text\",\"text\":\"args: $(echo "$*" | tr '\n' ' ' | tr -d '"' | sed 's/\\/\\\\/g')\"}]}}"
case "$*" in *--resume*) total=0.75 ;; *) total=0.25 ;; esac
echo "{\"type\":\"result\",\"subtype\":\"success\",\"is_error\":false,\"result\":\"ok: $prompt\",\"total_cost_usd\":$total}""#,
    );
    let mgr = manager(bin);
    let task = mgr.submit(spec()).unwrap();
    wait_terminal(&mgr, task.id).await;
    let first_turn = mgr.events(task.id, None).unwrap().len() as u64;

    let resumed = mgr.send_message(task.id, "e agora?".into()).unwrap();
    assert_eq!(resumed.turns, 2);
    let done = wait_terminal(&mgr, task.id).await;
    assert_eq!(done.status, TaskStatus::Completed);
    assert_eq!(done.summary.as_deref(), Some("ok: e agora?"));
    // `total_cost_usd` acumula na sessão: o segundo turno custou a diferença.
    assert_eq!(done.cost_usd, Some(0.75));

    let events = mgr.events(task.id, None).unwrap();
    assert!(events.iter().any(|e| matches!(e.kind, EventKind::Result { cost_usd: Some(c), .. } if c == 0.5)));
    assert!(events.windows(2).all(|w| w[1].seq == w[0].seq + 1));
    let second: Vec<_> = events.iter().filter(|e| e.seq > first_turn).map(|e| &e.kind).collect();
    assert_eq!(second[0], &EventKind::UserMessage { text: "e agora?".into(), attachments: vec![], message_id: None, from: None, author: None, by_tool: false });
    assert!(second.iter().any(
        |k| matches!(k, EventKind::Message { text } if text.contains("--resume sess-1"))
    ));
    let user_messages = events
        .iter()
        .filter(|e| matches!(e.kind, EventKind::UserMessage { .. }))
        .count();
    assert_eq!(user_messages, 2);
}

#[tokio::test]
async fn send_message_requires_idle_task_with_session() {
    let mgr = manager(fake_claude(
        r#"echo '{"type":"system","subtype":"init","session_id":"s"}'; sleep 30"#,
    ));
    let task = mgr.submit(spec()).unwrap();
    let mut rx = mgr.subscribe();
    while mgr.get_task(task.id).unwrap().session_id.is_none() {
        let _ = tokio::time::timeout(Duration::from_millis(200), rx.recv()).await;
    }
    assert!(matches!(
        mgr.send_message(task.id, "oi".into()),
        Err(av_core::ManagerError::Busy(_))
    ));
    mgr.cancel(task.id).unwrap();
    wait_terminal(&mgr, task.id).await;

    let no_session = manager(fake_claude("true"));
    let t = no_session.submit(spec()).unwrap();
    wait_terminal(&no_session, t.id).await;
    assert!(matches!(
        no_session.send_message(t.id, "oi".into()),
        Err(av_core::ManagerError::Refused(av_core::model::DeliveryReason::NoSession, _))
    ));
}

#[tokio::test]
async fn pages_tasks_from_newest_to_oldest() {
    let mgr = manager(fake_claude("true"));
    let mut ids = Vec::new();
    for _ in 0..5 {
        let task = mgr.submit(spec()).unwrap();
        wait_terminal(&mgr, task.id).await;
        ids.push(task.id);
    }
    ids.reverse();
    let first = mgr.list_tasks(2, None, &all()).unwrap();
    let second = mgr.list_tasks(2, Some(first[1].id), &all()).unwrap();
    let last = mgr.list_tasks(2, Some(second[1].id), &all()).unwrap();
    let seen: Vec<Uuid> = first.iter().chain(&second).chain(&last).map(|t| t.id).collect();
    assert_eq!(seen, ids);
    assert!(mgr.list_tasks(2, Some(last[0].id), &all()).unwrap().is_empty());
    assert_eq!(mgr.task_counts(&all()).unwrap().completed, 5);
    assert!(matches!(
        mgr.list_tasks(2, Some(Uuid::new_v4()), &all()),
        Err(av_core::ManagerError::NotFound(_))
    ));
}

#[tokio::test]
async fn deletes_only_stopped_tasks_with_their_events() {
    let mgr = manager(fake_claude("sleep 30"));
    let task = mgr.submit(spec()).unwrap();
    assert!(matches!(mgr.delete_task(task.id), Err(av_core::ManagerError::Busy(_))));

    mgr.cancel(task.id).unwrap();
    wait_terminal(&mgr, task.id).await;
    assert!(!mgr.events(task.id, None).unwrap().is_empty());
    let mut rx = mgr.subscribe();
    mgr.delete_task(task.id).unwrap();
    assert!(matches!(rx.recv().await.unwrap(), BusMessage::TaskDeleted(id) if id == task.id));
    assert!(matches!(mgr.get_task(task.id), Err(av_core::ManagerError::NotFound(_))));
    assert!(matches!(mgr.events(task.id, None), Err(av_core::ManagerError::NotFound(_))));
    assert!(matches!(mgr.delete_task(task.id), Err(av_core::ManagerError::NotFound(_))));
}

// Só no Unix: o Windows tira o espaço do fim do nome da pasta (`repo ` vira `repo`).
#[cfg(unix)]
#[tokio::test]
async fn mantém_o_caminho_exato_da_pasta_listada_ao_cadastrar_e_enviar_tarefa() {
    let mgr = manager(fake_claude("true"));
    let root = tempfile::tempdir().unwrap();
    let chosen = root.path().join("repo ");
    std::fs::create_dir(&chosen).unwrap();
    std::fs::create_dir(root.path().join("repo")).unwrap();

    let listing = mgr.browse_dirs(root.path().to_str()).unwrap();
    let entry = listing.dirs.iter().find(|dir| dir.name == "repo ").unwrap();
    let listing = mgr.browse_dirs(Some(&entry.path)).unwrap();
    let project = mgr.add_project(&listing.path, None).unwrap();
    let expected = av_core::paths::canonicalize(&chosen).unwrap();
    assert_eq!(listing.path, expected.to_str().unwrap());
    assert_eq!(project.path, listing.path);

    let task = mgr.submit(TaskSpec { cwd: project.path, ..spec() }).unwrap();
    let task = wait_terminal(&mgr, task.id).await;
    assert_eq!(task.spec.cwd, listing.path);
}

#[tokio::test]
async fn registers_projects_once_by_canonical_path() {
    let mgr = manager(fake_claude("true"));
    let dir = std::env::temp_dir().join(format!("av-proj-{}", Uuid::new_v4()));
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    let mut rx = mgr.subscribe();

    let project = mgr.add_project(&dir.join("sub/..").display().to_string(), None).unwrap();
    assert!(matches!(rx.recv().await.unwrap(), BusMessage::ProjectsChanged));
    assert_eq!(project.path, av_core::paths::canonicalize(&dir).unwrap().display().to_string());
    assert_eq!(project.name, dir.file_name().unwrap().to_string_lossy());
    assert!(matches!(
        mgr.add_project(&project.path, Some("outro".into())),
        Err(av_core::ManagerError::Conflict(_))
    ));
    assert!(mgr.add_project("/nao/existe/mesmo", None).is_err());
    assert_eq!(mgr.projects().unwrap(), vec![project.clone()]);

    mgr.remove_project(project.id).unwrap();
    assert!(mgr.projects().unwrap().is_empty());
    assert!(matches!(
        mgr.remove_project(project.id),
        Err(av_core::ManagerError::ProjectNotFound(_))
    ));
    cleanup(dir);
}

/// Repositório com um commit, para as tarefas isoladas.
fn git_project() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("av-proj-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let dir = av_core::paths::canonicalize(&dir).unwrap();
    let repo = git2::Repository::init(&dir).unwrap();
    // Checkout igual em todo sistema: sem isto, o `core.autocrlf=true` global do Git do Windows (que o libgit2
    // lê) poria CRLF no que o merge escreve na pasta do projeto.
    repo.config().unwrap().set_bool("core.autocrlf", false).unwrap();
    repo.set_head("refs/heads/main").unwrap();
    std::fs::write(dir.join("a.txt"), "original\n").unwrap();
    let mut index = repo.index().unwrap();
    index.add_path(std::path::Path::new("a.txt")).unwrap();
    index.write().unwrap();
    let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
    let sig = git2::Signature::now("Teste", "teste@example.com").unwrap();
    repo.commit(Some("HEAD"), &sig, &sig, "primeiro", &tree, &[]).unwrap();
    dir
}

const WRITES_FILE: &str = r#"read prompt
echo "$prompt" > feito.txt
echo '{"type":"system","subtype":"init","session_id":"sess-wt","model":"fake"}'
echo '{"type":"result","subtype":"success","is_error":false,"result":"ok"}'"#;

#[tokio::test]
async fn tarefa_isolada_roda_na_worktree_e_o_merge_traz_o_resultado() {
    let project = git_project();
    let mgr = manager(fake_claude(WRITES_FILE));
    let task = mgr
        .submit(TaskSpec { cwd: project.display().to_string(), isolated: true, ..spec() })
        .unwrap();
    let wt = task.worktree.clone().expect("worktree criada no submit");
    assert_eq!(task.spec.cwd, project.display().to_string());
    let done = wait_terminal(&mgr, task.id).await;
    assert_eq!(done.status, TaskStatus::Review);

    // O agent escreveu na worktree, não na pasta do projeto.
    assert!(std::path::Path::new(&wt.dir).join("feito.txt").exists());
    assert!(!project.join("feito.txt").exists());

    let review = mgr.task_review(task.id).await.unwrap();
    assert_eq!(review.files.len(), 1);
    assert_eq!(review.files[0].path, "feito.txt");
    assert_eq!(review.target_branch.as_deref(), Some("main"));

    let seq = mgr.last_change_seq().unwrap();
    let mut bus = mgr.subscribe();
    let before_merge = chrono::Utc::now();
    assert!(done.finished_at.unwrap() < before_merge);
    let merged = mgr.merge_worktree(task.id).await.unwrap();
    assert_eq!(merged.status, TaskStatus::Completed);
    // O período conta a hora do merge, não só a do último turno.
    let since = |since| mgr.list_tasks(10, None, &TaskFilter { since: Some(since), ..all() }).unwrap().len();
    assert_eq!((since(before_merge), since(chrono::Utc::now() + chrono::Duration::hours(1))), (1, 0));
    // O estado e a worktree saem juntos: um aviso e uma mudança só.
    let published = std::iter::from_fn(|| bus.try_recv().ok()).find_map(|m| match m {
        BusMessage::TaskUpdated(t) if t.id == task.id => Some(t),
        _ => None,
    }).expect("o merge avisa o barramento");
    assert_eq!((published.status, published.worktree.unwrap().state), (TaskStatus::Completed, av_core::WorktreeState::Merged));
    let changes = mgr.changes(seq, 10).unwrap().changes;
    assert_eq!(changes.iter().map(|c| (c.from_status, c.to_status)).collect::<Vec<_>>(), [(Some(TaskStatus::Review), Some(TaskStatus::Completed))]);
    let merged_wt = merged.worktree.unwrap();
    assert_eq!(merged_wt.state, av_core::WorktreeState::Merged);
    let closed = EventKind::WorktreeClosed { state: av_core::WorktreeState::Merged, commit: merged_wt.commit.clone(), pull: None };
    assert!(merged_wt.commit.is_some() && kinds(&mgr, task.id).last() == Some(&closed));
    assert!(project.join("feito.txt").exists());
    assert!(!std::path::Path::new(&wt.path).exists());
    // O diff continua disponível depois do merge.
    assert_eq!(mgr.task_review(task.id).await.unwrap().files.len(), 1);
    // Sem a worktree não há onde retomar a sessão, nem o que mesclar de novo.
    assert!(matches!(
        mgr.send_message(task.id, "mais".into()),
        Err(av_core::ManagerError::Refused(av_core::model::DeliveryReason::WorktreeClosed, _))
    ));
    assert!(matches!(mgr.merge_worktree(task.id).await, Err(av_core::ManagerError::Invalid(_))));
    cleanup(project);
}

/// O projeto de [`git_project`] com um `.env` ignorado e pedido pelo `.worktreeinclude`.
fn project_with_env() -> PathBuf {
    let project = git_project();
    for (name, text) in [(".gitignore", ".env\n.worktreeinclude\n"), (".worktreeinclude", ".worktreeinclude\n.env\n"), (".env", "SEGREDO=1\n")] {
        std::fs::write(project.join(name), text).unwrap();
    }
    project
}

fn notices(mgr: &Manager, id: Uuid) -> Vec<String> {
    mgr.events(id, None).unwrap().into_iter()
        .filter_map(|e| match e.kind { EventKind::Notice { text } => Some(text), _ => None })
        .collect()
}

#[tokio::test]
async fn worktree_recebe_o_worktreeinclude_e_a_conversa_conta() {
    let project = project_with_env();
    let mgr = manager(fake_claude("read prompt\ncat .env > lido.txt\necho '{\"type\":\"result\",\"subtype\":\"success\",\"is_error\":false,\"result\":\"ok\"}'"));
    let isolated = TaskSpec { cwd: project.display().to_string(), isolated: true, ..spec() };
    let task = mgr.submit(isolated.clone()).unwrap();
    assert_eq!(wait_terminal(&mgr, task.id).await.status, TaskStatus::Review);
    let told = notices(&mgr, task.id);
    assert!(told.len() == 1 && told[0].contains(".env, .worktreeinclude") && !told[0].contains("SEGREDO"), "{told:?}");
    // O agent leu o arquivo, e o diff só traz o que ele escreveu.
    let review = mgr.task_review(task.id).await.unwrap();
    assert_eq!(review.files.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(), ["lido.txt"]);
    assert!(review.files[0].patch.contains("+SEGREDO=1"));

    assert!(!mgr.set_worktree_include(false).unwrap().enabled);
    let task = mgr.submit(isolated).unwrap();
    wait_terminal(&mgr, task.id).await;
    assert!(notices(&mgr, task.id).is_empty());
    assert!(!PathBuf::from(task.worktree.unwrap().path).join(".env").exists());
    cleanup(project);
}

#[tokio::test]
async fn subtarefa_isolada_recebe_o_worktreeinclude_da_pasta_do_pai() {
    use av_core::orchestration::call;
    use serde_json::json;

    let project = project_with_env();
    let mgr = manager(fake_claude(ORCHESTRATED));
    let parent = mgr
        .submit(TaskSpec { prompt: "espera".into(), cwd: project.display().to_string(), autonomy: Autonomy::Full, isolated: true, ..spec() })
        .unwrap();
    let created = call(&mgr, parent.id, "delegate", &json!({ "agent": "claude", "prompt": "da subtarefa" })).await.unwrap();
    let created: serde_json::Value = serde_json::from_str(&created).unwrap();
    call(&mgr, parent.id, "wait", &json!({ "timeout_seconds": 10 })).await.unwrap();
    let child = mgr.get_task(created["id"].as_str().unwrap().parse().unwrap()).unwrap();
    let path = PathBuf::from(child.worktree.unwrap().path);
    assert_eq!(std::fs::read_to_string(path.join(".env")).unwrap(), "SEGREDO=1\n");
    assert_eq!(notices(&mgr, child.id).len(), 1);
    mgr.cancel(parent.id).unwrap();
    wait_terminal(&mgr, parent.id).await;
    cleanup(project);
}

/// A limpeza que falha depois do merge não desfaz o registro dele, e o daemon a repete. A branch em uso por outra
/// worktree faz a remoção falhar em qualquer sistema.
#[tokio::test]
async fn limpeza_que_falha_nao_perde_o_merge_e_e_repetida() {
    let project = git_project();
    let mgr = manager(fake_claude(WRITES_FILE));
    let task = mgr.submit(TaskSpec { cwd: project.display().to_string(), isolated: true, ..spec() }).unwrap();
    wait_terminal(&mgr, task.id).await;
    let wt = mgr.get_task(task.id).unwrap().worktree.unwrap();
    let holder = tempfile::tempdir().unwrap();
    let repo = git2::Repository::open(&project).unwrap();
    let head = repo.head().unwrap().peel_to_commit().unwrap();
    repo.branch("outra", &head, false).unwrap();
    let outra = repo.find_reference("refs/heads/outra").unwrap();
    let mut options = git2::WorktreeAddOptions::new();
    options.reference(Some(&outra));
    let other = repo.worktree("outra", &holder.path().join("wt"), Some(&options)).unwrap();
    std::fs::write(repo.path().join("worktrees/outra/HEAD"), format!("ref: refs/heads/{}\n", wt.branch)).unwrap();

    let merged = mgr.merge_worktree(task.id).await.unwrap();
    let pending = merged.worktree.unwrap();
    assert_eq!((merged.status, pending.state), (TaskStatus::Completed, av_core::WorktreeState::Merged));
    assert!(pending.cleanup_pending && pending.commit.is_some());
    assert!(project.join("feito.txt").exists());

    other.prune(Some(git2::WorktreePruneOptions::new().valid(true))).unwrap();
    tokio::time::timeout(Duration::from_secs(10), async {
        while mgr.get_task(task.id).unwrap().worktree.unwrap().cleanup_pending {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("a limpeza é repetida");
    assert!(repo.find_branch(&wt.branch, git2::BranchType::Local).is_err());
    cleanup(project);
}

/// O Windows não apaga a pasta atual de um processo: o merge vale mesmo assim, e a pasta sai quando ele fecha.
#[cfg(windows)]
#[tokio::test]
async fn pasta_presa_por_um_processo_nao_perde_o_merge() {
    let project = git_project();
    let mgr = manager(fake_claude(WRITES_FILE));
    let task = mgr.submit(TaskSpec { cwd: project.display().to_string(), isolated: true, ..spec() }).unwrap();
    wait_terminal(&mgr, task.id).await;
    let path = mgr.get_task(task.id).unwrap().worktree.unwrap().path;
    let mut holder = std::process::Command::new("cmd")
        .args(["/c", "pause"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .current_dir(&path)
        .spawn()
        .unwrap();
    // O processo só segura a pasta depois de iniciar: o aviso do `pause` diz que ele já está de pé.
    std::io::Read::read_exact(holder.stdout.as_mut().unwrap(), &mut [0u8; 1]).unwrap();

    let merged = mgr.merge_worktree(task.id).await.unwrap().worktree.unwrap();
    assert!(merged.state == av_core::WorktreeState::Merged && merged.cleanup_pending);
    assert!(project.join("feito.txt").exists());

    holder.kill().unwrap();
    holder.wait().unwrap();
    tokio::time::timeout(Duration::from_secs(20), async {
        while mgr.get_task(task.id).unwrap().worktree.unwrap().cleanup_pending {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("a pasta sai depois que o processo fecha");
    assert!(!std::path::Path::new(&path).exists());
    cleanup(project);
}

#[tokio::test]
async fn descartar_ou_apagar_a_tarefa_remove_a_worktree() {
    let project = git_project();
    let mgr = manager(fake_claude(WRITES_FILE));
    let isolated = || TaskSpec { cwd: project.display().to_string(), isolated: true, ..spec() };

    let first = mgr.submit(isolated()).unwrap();
    wait_terminal(&mgr, first.id).await;
    let discarded = mgr.discard_worktree(first.id).await.unwrap();
    assert_eq!(discarded.status, TaskStatus::Completed);
    let discarded = discarded.worktree.unwrap();
    assert_eq!(discarded.state, av_core::WorktreeState::Discarded);
    let closed = EventKind::WorktreeClosed { state: av_core::WorktreeState::Discarded, commit: None, pull: None };
    assert_eq!(kinds(&mgr, first.id).last(), Some(&closed));
    assert!(!std::path::Path::new(&discarded.path).exists());
    assert!(mgr.task_review(first.id).await.is_err());

    let second = mgr.submit(isolated()).unwrap();
    let path = second.worktree.clone().unwrap().path;
    wait_terminal(&mgr, second.id).await;
    mgr.delete_task(second.id).unwrap();
    assert!(!std::path::Path::new(&path).exists());
    assert!(!project.join("feito.txt").exists());
    assert_eq!(git2::Repository::open(&project).unwrap().branches(None).unwrap().count(), 1);
    cleanup(project);
}

#[tokio::test]
async fn tarefa_isolada_fora_de_repositorio_e_recusada() {
    let dir = std::env::temp_dir().join(format!("av-plain-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let mgr = manager(fake_claude(WRITES_FILE));
    let err = mgr.submit(TaskSpec { cwd: dir.display().to_string(), isolated: true, ..spec() });
    assert!(matches!(err, Err(av_core::ManagerError::Invalid(_))));
    cleanup(dir);
}

#[tokio::test]
async fn filtra_tarefas_por_projeto_coluna_agent_e_texto() {
    let project = git_project();
    let nested = project.join("sub");
    std::fs::create_dir_all(&nested).unwrap();
    let outside = std::env::temp_dir().join(format!("av-fora-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&outside).unwrap();
    let outside = av_core::paths::canonicalize(&outside).unwrap();

    let mgr = manager(fake_claude(WRITES_FILE));
    let root = mgr.add_project(&project.display().to_string(), None).unwrap();
    let sub = mgr.add_project(&nested.display().to_string(), None).unwrap();
    let at = |dir: &std::path::Path, prompt: &str, isolated: bool| TaskSpec {
        cwd: dir.display().to_string(),
        prompt: prompt.into(),
        isolated,
        ..spec()
    };
    let mut ids = Vec::new();
    for spec in [
        at(&project, "corrigir o LOGIN", false),
        at(&project, "isolada", true),
        at(&nested, "no subprojeto", false),
        at(&outside, "avulsa", false),
    ] {
        let task = mgr.submit(spec).unwrap();
        wait_terminal(&mgr, task.id).await;
        ids.push(task.id);
    }
    let [login, isolated, in_sub, loose] = ids[..] else { unreachable!() };
    let list = |filter: TaskFilter| {
        let mut ids: Vec<Uuid> = mgr.list_tasks(50, None, &filter).unwrap().iter().map(|t| t.id).collect();
        ids.sort();
        ids
    };
    let sorted = |mut v: Vec<Uuid>| {
        v.sort();
        v
    };
    let in_root = || TaskFilter { project: Some(ProjectScope::Project(root.id)), ..all() };

    // O projeto pai não leva as tarefas do projeto cadastrado dentro dele.
    assert_eq!(list(in_root()), sorted(vec![login, isolated]));
    assert_eq!(list(TaskFilter { project: Some(ProjectScope::Project(sub.id)), ..all() }), vec![in_sub]);
    assert!(list(TaskFilter { project: Some(ProjectScope::Outside), ..all() }).contains(&loose));
    assert!(!list(TaskFilter { project: Some(ProjectScope::Outside), ..all() }).contains(&login));

    // Quem terminou com a worktree aberta fica em revisão, fora das concluídas.
    let in_review = || TaskFilter { status: Some(TaskStatus::Review), ..in_root() };
    assert_eq!(list(in_review()), vec![isolated]);
    let done = TaskFilter { status: Some(TaskStatus::Completed), ..in_root() };
    assert_eq!(list(done), vec![login]);
    let counts = mgr.task_counts(&in_root()).unwrap();
    assert_eq!((counts.completed, counts.review), (1, 1));

    assert_eq!(list(TaskFilter { text: Some("login".into()), ..in_root() }), vec![login]);
    assert!(list(TaskFilter { agent: Some(AgentKind::Codex), ..all() }).is_empty());
    // Um período que já passou esconde o que terminou, menos o que aguarda revisão.
    let future = chrono::Utc::now() + chrono::Duration::hours(1);
    assert_eq!(list(TaskFilter { since: Some(future), ..in_root() }), vec![isolated]);

    let missing = TaskFilter { project: Some(ProjectScope::Project(Uuid::new_v4())), ..all() };
    assert!(matches!(mgr.list_tasks(10, None, &missing), Err(av_core::ManagerError::ProjectNotFound(_))));

    // Mesclar tira a tarefa da revisão. A tarefa sem worktree escreveu o mesmo arquivo no projeto.
    std::fs::remove_file(project.join("feito.txt")).unwrap();
    mgr.merge_worktree(isolated).await.unwrap();
    assert!(list(in_review()).is_empty());

    let events = mgr.events(login, None).unwrap();
    let tail = mgr.tail_events(login, 2).unwrap();
    assert_eq!(tail.iter().map(|e| e.seq).collect::<Vec<_>>(), events[events.len() - 2..].iter().map(|e| e.seq).collect::<Vec<_>>());

    cleanup(project);
    std::fs::remove_dir_all(outside).unwrap();
}

// ------------------------------------------------------------- orquestração

/// Com "espera" no prompt fica rodando; senão grava o prompt num arquivo e termina.
const ORCHESTRATED: &str = r#"read prompt
echo '{"type":"system","subtype":"init","session_id":"sess-o","model":"fake"}'
case "$prompt" in
  *espera*) sleep 30 ;;
  *) echo "$prompt" > feito.txt ;;
esac
echo '{"type":"result","subtype":"success","is_error":false,"result":"ok","total_cost_usd":0.25}'"#;

fn delegation(prompt: &str) -> av_core::Delegation {
    av_core::Delegation {
        preset: None,
        agent: Some(AgentKind::ClaudeCode),
        prompt: prompt.into(),
        role: None,
        model: None,
        effort: None,
        autonomy: None,
        isolated: None,
        work_item: None,
        review: None,
    }
}

fn plain_dir() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("av-plain-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    av_core::paths::canonicalize(&dir).unwrap()
}

#[tokio::test]
async fn veto_interno_impede_delegacao_antes_de_gravar_a_filha() {
    let dir = plain_dir();
    let mgr = manager(fake_claude(ORCHESTRATED));
    mgr.set_task_gate(std::sync::Arc::new(|_, parent, _| {
        if parent.is_some() { Err("sem delegação".into()) } else { Ok(()) }
    }));
    let parent = mgr.submit(TaskSpec { prompt: "espera".into(), cwd: dir.display().to_string(), autonomy: Autonomy::Full, ..spec() }).unwrap();
    running(&mgr, parent.id).await;
    let err = mgr.delegate(parent.id, delegation("espera")).unwrap_err();
    assert!(err.to_string().contains("sem delegação"), "{err}");
    assert_eq!(mgr.tree(parent.id).unwrap().len(), 1);
    mgr.cancel(parent.id).unwrap();
    wait_terminal(&mgr, parent.id).await;
    cleanup(dir);
}

#[tokio::test]
async fn subtarefa_entra_na_arvore_sem_passar_da_autonomia_do_pai() {
    let dir = plain_dir();
    let mgr = manager(fake_claude(ORCHESTRATED));
    let edit = TaskSpec { prompt: "espera".into(), cwd: dir.display().to_string(), autonomy: Autonomy::Full, ..spec() };
    let parent = mgr.submit(edit.clone()).unwrap();
    assert_eq!((parent.parent_id, parent.root_id), (None, None));

    let child = mgr
        .delegate(parent.id, av_core::Delegation { autonomy: Some(Autonomy::Full), ..delegation("espera") })
        .unwrap();
    assert_eq!(child.parent_id, Some(parent.id));
    assert_eq!(child.root_id, Some(parent.id));
    assert_eq!(child.spec.autonomy, Autonomy::Full, "não passa da autonomia do pai");
    assert_eq!(child.spec.cwd, dir.display().to_string());
    assert!(child.worktree.is_none(), "fora de um repositório roda na própria pasta");

    // Segundo nível ainda pode; o terceiro não.
    let grandchild = mgr.delegate(child.id, delegation("espera")).unwrap();
    assert_eq!(grandchild.root_id, Some(parent.id));
    assert!(matches!(mgr.delegate(grandchild.id, delegation("x")), Err(av_core::ManagerError::Invalid(_))));

    let ids = |tasks: Vec<av_core::Task>| tasks.into_iter().map(|t| t.id).collect::<Vec<_>>();
    assert_eq!(ids(mgr.tree(grandchild.id).unwrap()), [parent.id, child.id, grandchild.id]);
    assert_eq!(ids(mgr.children(parent.id).unwrap()), [child.id]);

    // Apagar com subtarefa rodando é recusado; cancelar o pai derruba a árvore inteira.
    assert!(matches!(mgr.delete_task(parent.id), Err(av_core::ManagerError::Busy(_))));
    mgr.cancel(parent.id).unwrap();
    for id in [parent.id, child.id, grandchild.id] {
        assert_eq!(wait_terminal(&mgr, id).await.status, TaskStatus::Cancelled);
    }
    // Parada, a tarefa não delega mais.
    assert!(matches!(mgr.delegate(parent.id, delegation("x")), Err(av_core::ManagerError::Invalid(_))));

    mgr.delete_task(parent.id).unwrap();
    assert!(mgr.list_tasks(10, None, &all()).unwrap().is_empty());
    cleanup(dir);
}

fn kinds(mgr: &Manager, id: Uuid) -> Vec<EventKind> {
    mgr.events(id, None).unwrap().into_iter().map(|e| e.kind).collect()
}

/// Quem cancelou, pelo último estado do log.
fn cancelled_by(mgr: &Manager, id: Uuid) -> Option<av_core::CancelledBy> {
    kinds(mgr, id).into_iter().rev().find_map(|e| match e {
        EventKind::Status { status, cancelled_by } => {
            assert_eq!(status, TaskStatus::Cancelled);
            Some(cancelled_by)
        }
        _ => None,
    })?
}

#[tokio::test]
async fn o_log_diz_quem_cancelou() {
    use av_core::CancelledBy;

    let dir = plain_dir();
    let mgr = manager(fake_claude(ORCHESTRATED));
    let parent = mgr
        .submit(TaskSpec { prompt: "espera".into(), cwd: dir.display().to_string(), autonomy: Autonomy::Full, ..spec() })
        .unwrap();
    let one = mgr.delegate(parent.id, delegation("espera")).unwrap();
    let two = mgr.delegate(parent.id, delegation("espera")).unwrap();
    running(&mgr, one.id).await;
    let args = serde_json::json!({ "id": one.id.to_string() });
    av_core::orchestration::call(&mgr, parent.id, "cancel", &args).await.unwrap();
    wait_terminal(&mgr, one.id).await;
    assert_eq!(cancelled_by(&mgr, one.id), Some(CancelledBy::Parent));

    // A subtarefa que cai junto leva quem cancelou o pai.
    mgr.cancel(parent.id).unwrap();
    for id in [parent.id, two.id] {
        wait_terminal(&mgr, id).await;
        assert_eq!(cancelled_by(&mgr, id), Some(CancelledBy::User));
    }
    cleanup(dir);
}

#[tokio::test]
async fn mudar_as_opcoes_do_turno_fica_no_log_antes_da_mensagem() {
    use av_core::{SettingChange, TurnSetting};

    let mgr = manager(fake_claude(ORCHESTRATED));
    let dir = plain_dir();
    let task = mgr.submit(TaskSpec { prompt: "oi".into(), cwd: dir.display().to_string(), autonomy: Autonomy::Full, ..spec() }).unwrap();
    wait_terminal(&mgr, task.id).await;
    let options = av_core::MessageOptions { effort: Some("high".into()), autonomy: Some(Autonomy::ReadOnly), ..Default::default() };
    mgr.send_message_with(task.id, "de novo".into(), options.clone()).unwrap();
    wait_terminal(&mgr, task.id).await;
    // As mesmas opções outra vez não são mudança.
    mgr.send_message_with(task.id, "mais uma".into(), options).unwrap();
    wait_terminal(&mgr, task.id).await;

    let log = kinds(&mgr, task.id);
    let at = log.iter().position(|e| matches!(e, EventKind::SettingsChanged { .. })).expect("a mudança no log");
    assert_eq!(
        log[at],
        EventKind::SettingsChanged {
            changes: vec![
                SettingChange { setting: TurnSetting::Effort, from: None, to: Some("high".into()) },
                SettingChange { setting: TurnSetting::Autonomy, from: Some("full".into()), to: Some("read_only".into()) },
            ]
        }
    );
    let message = log.iter().position(|e| matches!(e, EventKind::UserMessage { text, .. } if text == "de novo")).unwrap();
    assert!(at < message);
    assert_eq!(log.iter().filter(|e| matches!(e, EventKind::SettingsChanged { .. })).count(), 1);
    cleanup(dir);
}

#[tokio::test]
async fn limite_de_subtarefas_simultaneas() {
    let dir = plain_dir();
    let mgr = manager(fake_claude(ORCHESTRATED));
    let parent = mgr
        .submit(TaskSpec { prompt: "espera".into(), cwd: dir.display().to_string(), autonomy: Autonomy::Full, ..spec() })
        .unwrap();
    let limit = mgr.limits().max_active;
    let children: Vec<_> = (0..limit).map(|_| mgr.delegate(parent.id, delegation("espera")).unwrap()).collect();
    for child in &children {
        running(&mgr, child.id).await;
    }
    let queued = mgr.delegate(parent.id, delegation("espera")).unwrap();
    assert_eq!(mgr.queue_position(&queued), Some(1));

    // Quando uma termina, abre vaga.
    mgr.cancel(children[0].id).unwrap();
    wait_terminal(&mgr, children[0].id).await;
    running(&mgr, queued.id).await;

    // `wait_tasks` devolve o estado do momento quando o tempo acaba.
    let waited = mgr.wait_tasks(&[children[0].id, children[1].id], Duration::from_millis(50)).await.unwrap();
    assert_eq!(waited[0].status, TaskStatus::Cancelled);
    assert!(!waited[1].status.is_settled());

    mgr.cancel(parent.id).unwrap();
    wait_terminal(&mgr, parent.id).await;
    cleanup(dir);
}

#[tokio::test]
async fn result_devolve_a_resposta_da_subtarefa_sem_saber_de_onde_ela_parte() {
    use av_core::orchestration::call;
    use serde_json::json;

    let project = git_project();
    let mgr = manager(fake_claude(ORCHESTRATED));
    let parent = mgr
        .submit(TaskSpec { prompt: "espera".into(), cwd: project.display().to_string(), autonomy: Autonomy::Full, ..spec() })
        .unwrap();
    running(&mgr, parent.id).await;
    let created = call(&mgr, parent.id, "delegate", &json!({ "agent": "claude", "prompt": "da subtarefa" })).await.unwrap();
    let created: serde_json::Value = serde_json::from_str(&created).unwrap();
    call(&mgr, parent.id, "wait", &json!({ "timeout_seconds": 10 })).await.unwrap();
    let child = mgr.get_task(created["id"].as_str().unwrap().parse().unwrap()).unwrap();

    // A worktree foi para um commit mais novo do projeto, e o reflog que contaria isso não existe mais.
    let repo = git2::Repository::open(&project).unwrap();
    let old = repo.head().unwrap().peel_to_commit().unwrap();
    let sig = git2::Signature::now("Teste", "teste@example.com").unwrap();
    let new = repo.commit(Some("HEAD"), &sig, &sig, "o projeto andou", &old.tree().unwrap(), &[&old]).unwrap();
    let worktree = git2::Repository::open(&child.worktree.as_ref().unwrap().path).unwrap();
    worktree.reset(&worktree.find_object(new, None).unwrap(), git2::ResetType::Hard, None).unwrap();
    std::fs::remove_file(worktree.path().join("logs").join("HEAD")).unwrap();
    assert!(matches!(mgr.task_review(child.id).await, Err(av_core::ManagerError::StartUnknown(_))));

    let result = call(&mgr, parent.id, "result", &json!({ "id": child.id.to_string() })).await.unwrap();
    let head: serde_json::Value = serde_json::from_str(result.split("\n\n").next().unwrap()).unwrap();
    assert_eq!(head["summary"], "ok");
    assert!(result.contains("diff indisponível"), "{result}");

    // Mesclar vale assim mesmo, e o aviso não vira um diff contra a base antiga.
    drop((worktree, old));
    mgr.merge_worktree(child.id).await.unwrap();
    assert!(project.join("feito.txt").exists());
    assert!(matches!(mgr.task_review(child.id).await, Err(av_core::ManagerError::StartUnknown(_))));
    mgr.cancel(parent.id).unwrap();
}

#[tokio::test]
async fn ferramentas_delegam_esperam_e_mesclam_na_worktree_do_pai() {
    use av_core::orchestration::call;
    use serde_json::json;

    let project = git_project();
    let mgr = manager(fake_claude(ORCHESTRATED));
    // O pai também está isolado: a subtarefa parte da worktree dele e volta para ela.
    let parent = mgr
        .submit(TaskSpec {
            prompt: "espera".into(),
            cwd: project.display().to_string(),
            autonomy: Autonomy::Full,
            isolated: true,
            ..spec()
        })
        .unwrap();
    let parent_dir = PathBuf::from(parent.worktree.clone().unwrap().dir);

    let created = call(&mgr, parent.id, "delegate", &json!({ "agent": "claude", "prompt": "da subtarefa" }))
        .await
        .unwrap();
    let created: serde_json::Value = serde_json::from_str(&created).unwrap();
    let id = created["id"].as_str().unwrap().to_owned();
    let child = mgr.get_task(id.parse().unwrap()).unwrap();
    assert_eq!(child.spec.cwd, parent_dir.display().to_string());

    let waited = call(&mgr, parent.id, "wait", &json!({ "timeout_seconds": 10 })).await.unwrap();
    let waited: serde_json::Value = serde_json::from_str(&waited).unwrap();
    assert_eq!(waited["done"], true);
    assert_eq!(waited["tasks"][0]["status"], "review");
    let child_wt = mgr.get_task(child.id).unwrap().worktree.expect("quem escreve roda isolado por padrão");

    // Aceita o começo do id; o resultado traz o diff da worktree.
    let result = call(&mgr, parent.id, "result", &json!({ "id": &id[..8] })).await.unwrap();
    assert!(result.contains("- feito.txt (+1 -0)") && !result.contains("+da subtarefa") && result.contains("`diff: true`"), "{result}");
    let result = call(&mgr, parent.id, "result", &json!({ "id": &id[..8], "diff": true })).await.unwrap();
    assert!(result.contains("feito.txt") && result.contains("+da subtarefa"), "{result}");

    assert!(!parent_dir.join("feito.txt").exists());
    call(&mgr, parent.id, "merge", &json!({ "id": id })).await.unwrap();
    assert_eq!(std::fs::read_to_string(parent_dir.join("feito.txt")).unwrap(), "da subtarefa\n");
    assert!(!project.join("feito.txt").exists(), "o projeto só muda quando o pai for mesclado");
    assert!(!std::path::Path::new(&child_wt.path).exists());

    // Uma tarefa não mexe em subtarefa que não é dela.
    let other = mgr
        .submit(TaskSpec { prompt: "espera".into(), cwd: project.display().to_string(), autonomy: Autonomy::Full, ..spec() })
        .unwrap();
    assert!(call(&mgr, other.id, "result", &json!({ "id": id })).await.is_err());
    assert!(call(&mgr, other.id, "wait", &json!({})).await.is_err());
    assert!(call(&mgr, parent.id, "nao_existe", &json!({})).await.is_err());

    for id in [parent.id, other.id] {
        mgr.cancel(id).unwrap();
        wait_terminal(&mgr, id).await;
    }
    mgr.delete_task(parent.id).unwrap();
    cleanup(project);
}

#[tokio::test]
async fn so_quem_pode_escrever_recebe_as_ferramentas_de_orquestracao() {
    // A CLI falsa devolve os próprios argumentos como resposta.
    let bin = fake_claude(
        r#"read prompt
printf '{"type":"result","subtype":"success","is_error":false,"result":"%s"}\n' "$(echo "$@" | tr '\n' ' ' | tr -d '"\\')""#,
    );
    let mgr = manager(bin);
    mgr.enable_orchestration("http://127.0.0.1:7317/mcp/");

    let edit = mgr.submit(TaskSpec { autonomy: Autonomy::Full, ..spec() }).unwrap();
    let args = wait_terminal(&mgr, edit.id).await.summary.unwrap();
    assert!(args.contains(&format!("http://127.0.0.1:7317/mcp/{}", edit.id)), "{args}");
    assert!(args.contains("--allowedTools mcp__agent_vision"), "{args}");

    let read_only = mgr.submit(spec()).unwrap();
    let args = wait_terminal(&mgr, read_only.id).await.summary.unwrap();
    assert!(!args.contains("mcp"), "{args}");
}

#[tokio::test]
async fn token_do_mcp_vale_so_para_a_tarefa_e_so_enquanto_o_turno_esta_aberto() {
    // A CLI falsa grava o token que recebeu no ambiente e espera o teste liberar.
    let dir = std::env::temp_dir().join(format!("av-token-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let (seen, release) = (dir.join("token"), dir.join("pode-terminar"));
    let bin = fake_claude(&format!(
        r#"read prompt
printf '%s' "$AV_MCP_TOKEN" > '{seen}.tmp' && mv '{seen}.tmp' '{seen}'
while [ ! -f '{release}' ]; do sleep 0.05; done
echo '{{"type":"result","subtype":"success","is_error":false,"result":"ok"}}'"#,
        seen = seen.display(),
        release = release.display(),
    ));
    let mgr = manager(bin);
    mgr.enable_orchestration("http://127.0.0.1:7317/mcp/");

    let task = mgr.submit(TaskSpec { autonomy: Autonomy::Full, ..spec() }).unwrap();
    let token = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            if let Ok(token) = std::fs::read_to_string(&seen) {
                return token;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("a CLI falsa não recebeu o token");
    assert_eq!(token.len(), 64, "{token}");
    assert!(mgr.task_token_matches(task.id, &token));
    assert!(!mgr.task_token_matches(task.id, "outro"));
    assert!(!mgr.task_token_matches(Uuid::new_v4(), &token), "token de uma tarefa não vale em outra");

    std::fs::write(&release, "").unwrap();
    wait_terminal(&mgr, task.id).await;
    tokio::time::timeout(Duration::from_secs(5), async {
        while mgr.task_token_matches(task.id, &token) {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("o token continuou valendo depois do fim do turno");
    cleanup(dir);
}

// ------------------------------------------------------------------ presets

fn preset_input(name: &str) -> av_core::PresetInput {
    av_core::PresetInput {
        name: name.into(),
        description: "para testes".into(),
        agent: AgentKind::ClaudeCode,
        model: Some("  haiku ".into()),
        effort: None,
        autonomy: Autonomy::Full,
        isolated: false,
        instructions: "Responda sempre em versos.".into(),
        delegates_to: Vec::new(),
        mcp_servers: Vec::new(),
        plugin_tools: Vec::new(),
        connections: Vec::new(),
        skills: Vec::new(),
        avatar: None,
    }
}

#[tokio::test]
async fn preset_com_plugin_leva_o_mcp_do_daemon_a_tarefa_que_so_le() {
    let bin = fake_claude(
        r#"read prompt
printf '{"type":"result","subtype":"success","is_error":false,"result":"%s"}\n' "$(echo "$@" | tr -d '"\\\n')""#,
    );
    let mgr = manager(bin);
    mgr.enable_orchestration("http://127.0.0.1:7317/mcp/");
    let preset = mgr
        .create_preset(av_core::PresetInput { plugin_tools: vec!["ai-memory".into()], autonomy: Autonomy::ReadOnly, ..preset_input("Com memória") })
        .unwrap();

    // O acesso vem do preset: a tarefa só leitura, que não delega, recebe o MCP do daemon só por ele.
    let task = mgr.submit(TaskSpec { preset_id: Some(preset.id), ..spec() }).unwrap();
    assert_eq!(task.spec.plugin_tools, ["ai-memory"]);
    let done = wait_terminal(&mgr, task.id).await;
    let args = done.summary.clone().unwrap();
    assert!(args.contains(&format!("http://127.0.0.1:7317/mcp/{}", task.id)), "{args}");
    assert!(!mgr.can_delegate(&done));
    assert!(Manager::uses_plugin_tools(&done));

    // O Oh My Pi também recebe, e sem o preset a tarefa não pede o MCP.
    let mut omp = done.clone();
    omp.spec.agent = AgentKind::Omp;
    assert!(Manager::uses_plugin_tools(&omp));
    let plain = mgr.submit(spec()).unwrap();
    assert!(plain.spec.plugin_tools.is_empty());
    let args = wait_terminal(&mgr, plain.id).await.summary.unwrap();
    assert!(!args.contains("/mcp/"), "{args}");
}

fn mcp_server(name: &str, token_env: Option<&str>) -> av_core::McpServerRef {
    av_core::McpServerRef {
        name: name.into(),
        url: format!("https://{name}.exemplo.com/mcp"),
        token_env: token_env.map(str::to_owned),
    }
}

#[tokio::test]
async fn servidores_mcp_do_preset_viram_conexoes_e_a_tarefa_copia_os_nomes() {
    let mgr = manager(fake_claude("true"));
    let bad = |servers: Vec<av_core::McpServerRef>| {
        mgr.create_preset(av_core::PresetInput { mcp_servers: servers, ..preset_input("Ruim") }).unwrap_err().to_string()
    };
    assert!(bad(vec![mcp_server("agent_vision", None)]).contains("reservado"));
    assert!(bad(vec![mcp_server("a", None), mcp_server("a", None)]).contains("dois servidores"));
    let http = av_core::McpServerRef { url: "http://exemplo.com".into(), ..mcp_server("x", None) };
    assert!(bad(vec![http]).contains("http://"));
    assert!(bad(vec![mcp_server("x", Some("token"))]).contains("variável"));

    // O servidor do preset vira uma conexão (decisão 0013), que o preset cita pelo nome.
    let preset = mgr
        .create_preset(av_core::PresetInput {
            mcp_servers: vec![av_core::McpServerRef { name: " jira ".into(), ..mcp_server("jira", Some("JIRA_TOKEN")) }],
            ..preset_input("Com MCP")
        })
        .unwrap();
    assert!(preset.mcp_servers.is_empty());
    assert_eq!(preset.connections, ["jira"]);
    let connection = mgr.connection("jira").unwrap();
    assert_eq!(
        connection.credential.map(|c| c.source),
        Some(av_core::connections::CredentialSource::Env { var: "JIRA_TOKEN".into() })
    );

    // O envio copia os nomes do preset; servidores soltos no pedido ficam de fora.
    let task = mgr
        .submit(TaskSpec { preset_id: Some(preset.id), mcp_servers: vec![mcp_server("outro", None)], ..spec() })
        .unwrap();
    assert_eq!(task.spec.connections.as_deref(), Some(&["jira".to_owned()][..]));
    assert!(task.spec.mcp_servers.is_empty());
    assert!(Manager::uses_connections(&task));
    wait_terminal(&mgr, task.id).await;
    // Editar o preset depois não muda a tarefa.
    mgr.update_preset(preset.id, preset_input("Com MCP")).unwrap();
    assert_eq!(mgr.get_task(task.id).unwrap().spec.connections.as_deref(), Some(&["jira".to_owned()][..]));

    // Sem preset: a lista é validada e não pode escolher variável de ambiente do daemon.
    let err = mgr.submit(TaskSpec { mcp_servers: vec![mcp_server("x", Some("HOME"))], ..spec() }).unwrap_err();
    assert!(err.to_string().contains("só vale num preset"), "{err}");
    let err = mgr.submit(TaskSpec { mcp_servers: vec![mcp_server("Ruim", None)], ..spec() }).unwrap_err();
    assert!(err.to_string().contains("inválido"), "{err}");
    let loose = mgr.submit(TaskSpec { mcp_servers: vec![mcp_server("livre", None)], ..spec() }).unwrap();
    assert_eq!(loose.spec.mcp_servers, vec![mcp_server("livre", None)]);
    wait_terminal(&mgr, loose.id).await;
}

#[tokio::test]
async fn plugins_com_ferramentas_sao_copiados_no_envio_e_nao_escolhidos_pelo_cliente() {
    let mgr = manager(fake_claude("true"));
    let bad = |ids: &[&str]| {
        let plugin_tools = ids.iter().map(|s| s.to_string()).collect();
        mgr.create_preset(av_core::PresetInput { plugin_tools, ..preset_input("Ruim") }).unwrap_err().to_string()
    };
    assert!(bad(&["Maiusculo"]).contains("inválido"));
    assert!(bad(&["a"]).contains("inválido"));
    assert!(bad(&["um_dois"]).contains("inválido"));
    let many: Vec<String> = (0..=av_core::MAX_PLUGIN_TOOLS).map(|i| format!("p{i}")).collect();
    assert!(bad(&many.iter().map(String::as_str).collect::<Vec<_>>()).contains("até"));

    let preset = mgr
        .create_preset(av_core::PresetInput {
            plugin_tools: vec![" fluxo ".into(), "fluxo".into(), "docs".into()],
            ..preset_input("Com plugin")
        })
        .unwrap();
    assert_eq!(preset.plugin_tools, ["fluxo", "docs"]);

    let task = mgr.submit(TaskSpec { preset_id: Some(preset.id), ..spec() }).unwrap();
    assert_eq!(task.spec.plugin_tools, ["fluxo", "docs"]);
    assert!(Manager::uses_plugin_tools(&task));
    wait_terminal(&mgr, task.id).await;
    // Editar o preset depois não muda a tarefa.
    mgr.update_preset(preset.id, av_core::PresetInput { plugin_tools: Vec::new(), ..preset_input("Com plugin") }).unwrap();
    assert_eq!(mgr.get_task(task.id).unwrap().spec.plugin_tools, ["fluxo", "docs"]);

    // Sem preset, o envio não escolhe plugins.
    let err = mgr.submit(TaskSpec { plugin_tools: vec!["fluxo".into()], ..spec() }).unwrap_err();
    assert!(err.to_string().contains("não pode escolher ferramentas de plugin"), "{err}");
    // O Oh My Pi também recebe, em qualquer autonomia (pela extensão).
    let omp = av_core::Task { spec: TaskSpec { agent: AgentKind::Omp, autonomy: Autonomy::ReadOnly, ..task.spec.clone() }, ..task };
    assert!(Manager::uses_plugin_tools(&omp));
}

#[test]
fn nomes_antigos_de_autonomia_viram_total_e_a_lista_de_comandos_e_ignorada() {
    // Bancos, bundles e clientes de antes da ADR 0050.
    for old in ["edit", "ask", "full"] {
        assert_eq!(serde_json::from_value::<Autonomy>(serde_json::json!(old)).unwrap(), Autonomy::Full, "{old}");
        assert_eq!(old.parse::<Autonomy>().unwrap(), Autonomy::Full, "{old}");
    }
    assert_eq!(serde_json::to_value(Autonomy::Full).unwrap(), "full");
    assert_eq!(serde_json::from_value::<Autonomy>(serde_json::json!("read_only")).unwrap(), Autonomy::ReadOnly);
    let input: av_core::PresetInput = serde_json::from_value(serde_json::json!({
        "name": "Antigo", "agent": "claude_code", "autonomy": "edit", "commands": ["gh"]
    })).unwrap();
    assert_eq!(input.autonomy, Autonomy::Full);
}

#[tokio::test]
async fn presets_vem_prontos_e_sao_validados() {
    let mgr = manager(fake_claude("true"));
    let starter = mgr.presets().unwrap();
    let lead = starter.iter().find(|p| p.name == "Tech lead").expect("presets iniciais");
    let mut names: Vec<&str> = starter.iter().map(|p| p.name.as_str()).collect();
    names.sort_unstable();
    assert_eq!(names, ["Caçador de bugs", "Implementador", "Integrador", "Investigador", "Revisor", "Tech lead", "Testador"]);
    let mut others: Vec<Uuid> = starter.iter().filter(|p| p.id != lead.id).map(|p| p.id).collect();
    let mut targets = lead.delegates_to.clone();
    others.sort_unstable();
    targets.sort_unstable();
    assert_eq!(targets, others, "o Tech lead delega a todos os outros");
    let task = mgr.submit(TaskSpec { preset_id: Some(lead.id), autonomy: Autonomy::Full, ..spec() }).unwrap();
    assert!(mgr.can_delegate(&task));
    assert_eq!(mgr.delegable_presets(&task).unwrap().len(), 6);
    let sent = task.spec.instructions.unwrap();
    assert!(["o Testador a use", "use o Caçador de bugs", "use o Integrador"].iter().all(|text| sent.contains(text)), "{sent}");

    let created = mgr.create_preset(preset_input("Poeta")).unwrap();
    assert_eq!(created.model.as_deref(), Some("haiku"));
    // Nome único sem diferenciar maiúsculas, e nunca igual ao de um agent.
    assert!(matches!(mgr.create_preset(preset_input("poeta")), Err(av_core::ManagerError::Conflict(_))));
    for bad in ["", "claude", "omp"] {
        assert!(matches!(mgr.create_preset(preset_input(bad)), Err(av_core::ManagerError::Invalid(_))), "{bad}");
    }
    let to_self = av_core::PresetInput { delegates_to: vec![created.id], ..preset_input("Poeta") };
    assert!(matches!(mgr.update_preset(created.id, to_self), Err(av_core::ManagerError::Invalid(_))));

    // Apagar tira o preset da lista de quem delegava para ele.
    let boss = mgr
        .create_preset(av_core::PresetInput { delegates_to: vec![created.id], ..preset_input("Chefe") })
        .unwrap();
    mgr.delete_preset(created.id).unwrap();
    let boss = mgr.presets().unwrap().into_iter().find(|p| p.id == boss.id).unwrap();
    assert!(boss.delegates_to.is_empty());
    assert!(matches!(mgr.delete_preset(created.id), Err(av_core::ManagerError::PresetNotFound(_))));
}

/// Um banco de antes da marca `builtin`: os presets são adotados pelo nome, atualizados uma vez, e os
/// criados ou apagados pelo usuário ficam como estão.
#[tokio::test]
async fn presets_padrao_de_um_banco_antigo_sao_marcados_e_atualizados() {
    let path = std::env::temp_dir().join(format!("av-presets-{}.db", Uuid::new_v4()));
    let open = || Manager::with_binaries(Store::open(&path).unwrap(), HashMap::from([(AgentKind::ClaudeCode, fake_claude("true"))])).unwrap();
    // Monta o banco antigo: sem marca e sem versão, com um preset do usuário e sem o Investigador.
    let (lead, reviewer, mine) = {
        let mgr = manager(fake_claude("true"));
        let all = mgr.presets().unwrap();
        let get = |name: &str| all.iter().find(|p| p.name == name).unwrap().clone();
        let mine = mgr.create_preset(preset_input("Meu")).unwrap();
        (get("Tech lead"), get("Revisor"), mine)
    };
    let store = Store::open(&path).unwrap();
    store.mark_once("presets_seeded").unwrap();
    // De antes dos avatares também: sem arte e sem a marca de que ela já foi dada.
    store.set_setting("builtin_preset_avatars", "0").unwrap();
    for preset in [
        av_core::Preset { builtin: None, avatar: None, instructions: "velhas".into(), delegates_to: vec![reviewer.id, mine.id], ..lead.clone() },
        av_core::Preset { builtin: None, model: Some("opus".into()), ..reviewer.clone() },
        mine.clone(),
    ] {
        assert!(store.save_preset(&preset).unwrap());
    }
    drop(store);

    let mgr = open();
    let all = mgr.presets().unwrap();
    assert!(!all.iter().any(|p| p.name == "Investigador"), "o que foi apagado não volta");
    assert_eq!(all.len(), 6, "os três de antes e os três padrões novos");
    let by_id = |id: Uuid| all.iter().find(|p| p.id == id).unwrap();
    let builtin = |key: &str| all.iter().find(|p| p.builtin.as_deref() == Some(key)).unwrap().id;
    assert_eq!(by_id(lead.id).builtin.as_deref(), Some("tech_lead"));
    assert_eq!(by_id(lead.id).avatar, Some(av_core::Avatar::Art { id: "compass".into() }), "adotado pelo nome, ganha a arte");
    assert!(by_id(lead.id).instructions.contains(&format!("{{{{preset:{}}}}}", reviewer.id)));
    assert_eq!(
        by_id(lead.id).delegates_to,
        vec![reviewer.id, builtin("bug_hunter"), builtin("tester"), builtin("integrator"), mine.id],
        "os padrões, e depois o que o usuário acrescentou"
    );
    assert_eq!(by_id(reviewer.id).model.as_deref(), Some("opus"));
    assert_eq!(by_id(mine.id), &mine);
    let updated = by_id(reviewer.id);
    assert_eq!(updated.autonomy, Autonomy::Full);

    // Editar mantém a marca, duplicar não a copia, e a subida seguinte não desfaz a edição.
    let mut input = preset_input("Líder");
    input.instructions = "minhas".into();
    assert_eq!(mgr.update_preset(lead.id, input).unwrap().builtin.as_deref(), Some("tech_lead"));
    assert_eq!(mgr.duplicate_preset(lead.id).unwrap().builtin, None);
    drop(mgr);
    let kept = open().presets().unwrap().into_iter().find(|p| p.id == lead.id).unwrap();
    assert_eq!((kept.name.as_str(), kept.instructions.as_str()), ("Líder", "minhas"));
    std::fs::remove_file(&path).ok();
}

/// Os três padrões que chegaram na versão 4 das definições.
const NEW_BUILTIN: [&str; 3] = ["bug_hunter", "tester", "integrator"];

/// Um banco como a versão anterior do app o deixava: os quatro padrões, definições na versão 3 e nenhum registro do que já
/// foi oferecido.
fn database_before_new_builtins() -> std::path::PathBuf {
    let path = std::env::temp_dir().join(format!("av-new-presets-{}.db", Uuid::new_v4()));
    drop(open_presets(&path));
    let store = Store::open(&path).unwrap();
    let all = store.list_presets().unwrap();
    let new: Vec<Uuid> = all.iter().filter(|p| is_new_builtin(p)).map(|p| p.id).collect();
    assert_eq!(new.len(), 3);
    for id in &new {
        store.delete_preset(*id).unwrap();
    }
    for mut preset in all.into_iter().filter(|p| !new.contains(&p.id)) {
        preset.delegates_to.retain(|id| !new.contains(id));
        store.save_preset(&preset).unwrap();
    }
    drop(store);
    let conn = rusqlite::Connection::open(&path).unwrap();
    conn.execute("DELETE FROM settings WHERE key = 'builtin_presets_revisions'", []).unwrap();
    conn.execute("UPDATE settings SET data = '3' WHERE key = 'builtin_presets_version'", []).unwrap();
    path
}

fn open_presets(path: &std::path::Path) -> Manager {
    Manager::with_binaries(Store::open(path).unwrap(), HashMap::from([(AgentKind::ClaudeCode, fake_claude("true"))])).unwrap()
}

/// O registro em que cada chave de `older` está numa revisão antiga e as outras, na atual.
fn received(older: &[(&str, u32)]) -> String {
    let mut all: HashMap<&str, u32> = av_core::presets::BUILTIN.iter().map(|key| (*key, av_core::presets::VERSION)).collect();
    all.extend(older.iter().copied());
    serde_json::to_string(&all).unwrap()
}

fn is_new_builtin(preset: &av_core::Preset) -> bool {
    preset.builtin.as_deref().is_some_and(|key| NEW_BUILTIN.contains(&key))
}

#[tokio::test]
async fn quem_atualiza_ganha_os_padroes_novos_uma_vez_e_o_apagado_nao_volta() {
    let path = database_before_new_builtins();
    // Antes de atualizar: o Investigador apagado e um preset do usuário na lista do Tech lead.
    let mine = {
        let store = Store::open(&path).unwrap();
        let all = store.list_presets().unwrap();
        assert_eq!(all.len(), 4);
        let get = |key: &str| all.iter().find(|p| p.builtin.as_deref() == Some(key)).unwrap().clone();
        let researcher = get("researcher");
        let mine = av_core::Preset { id: Uuid::new_v4(), name: "Meu".into(), builtin: None, ..researcher.clone() };
        store.save_preset(&mine).unwrap();
        store.delete_preset(researcher.id).unwrap();
        let mut lead = get("tech_lead");
        lead.delegates_to.retain(|id| *id != researcher.id);
        lead.delegates_to.push(mine.id);
        store.save_preset(&lead).unwrap();
        mine
    };

    let mgr = open_presets(&path);
    let all = mgr.presets().unwrap();
    let id_of = |key: &str| all.iter().find(|p| p.builtin.as_deref() == Some(key)).map(|p| p.id);
    assert_eq!(all.len(), 7, "três padrões antigos, o do usuário e os três novos");
    assert_eq!(id_of("researcher"), None, "o padrão antigo apagado continua apagado");
    assert!(all.iter().filter(|p| is_new_builtin(p)).all(|p| p.avatar.is_some()));
    assert_eq!(all.iter().find(|p| p.id == mine.id), Some(&mine));
    let lead = all.iter().find(|p| p.builtin.as_deref() == Some("tech_lead")).unwrap();
    let expected = ["implementer", "reviewer", "bug_hunter", "tester", "integrator"].map(|key| id_of(key).unwrap());
    assert_eq!(lead.delegates_to, [&expected[..], &[mine.id]].concat(), "ganha os três e mantém o do usuário");
    for key in NEW_BUILTIN {
        assert!(lead.instructions.contains(&av_core::presets::reference(id_of(key).unwrap())), "{key}");
    }

    // Apagado, não volta: nem reabrindo, nem com uma revisão nova das definições.
    let tester = id_of("tester").unwrap();
    mgr.delete_preset(tester).unwrap();
    drop(mgr);
    let without_tester = |when: &str| {
        let all = open_presets(&path).presets().unwrap();
        assert_eq!(all.len(), 6, "{when}");
        assert!(!all.iter().any(|p| matches!(p.builtin.as_deref(), Some("tester" | "researcher"))), "{when}");
        assert!(!all.iter().any(|p| p.delegates_to.contains(&tester)), "{when}");
    };
    without_tester("reabrir");
    let store = Store::open(&path).unwrap();
    store.set_setting("builtin_presets_version", "3").unwrap();
    store.set_setting("builtin_presets_revisions", &received(&[("tester", 1), ("researcher", 1), ("tech_lead", 1)])).unwrap();
    drop(store);
    without_tester("revisão nova das definições");
    std::fs::remove_file(&path).ok();
}

/// Todos os padrões de `path` como o usuário os editou: instruções dele e a worktree ao contrário.
fn edit_all_presets(path: &std::path::Path) -> Vec<av_core::Preset> {
    let store = Store::open(path).unwrap();
    let edited: Vec<av_core::Preset> = store
        .list_presets()
        .unwrap()
        .into_iter()
        .map(|p| av_core::Preset { instructions: "minhas".into(), description: "minha".into(), isolated: !p.isolated, ..p })
        .collect();
    for preset in &edited {
        assert!(store.save_preset(preset).unwrap());
    }
    edited
}

/// Das que o usuário editou, as chaves que a subida trocou.
fn changed_keys(edited: &[av_core::Preset], now: &[av_core::Preset]) -> Vec<String> {
    let mut keys: Vec<String> = edited
        .iter()
        .filter(|mine| now.iter().find(|p| p.id == mine.id) != Some(mine))
        .map(|p| p.builtin.clone().unwrap())
        .collect();
    keys.sort_unstable();
    keys
}

/// Da versão anterior do app para esta, só o Tech lead mudou: o Implementador com a worktree desligada continua assim.
#[tokio::test]
async fn a_atualizacao_so_reaplica_o_padrao_que_mudou() {
    let path = database_before_new_builtins();
    let edited = edit_all_presets(&path);
    let implementer = edited.iter().find(|p| p.builtin.as_deref() == Some("implementer")).unwrap();
    assert!(!implementer.isolated, "worktree desligada pelo usuário");

    let all = open_presets(&path).presets().unwrap();
    assert_eq!(changed_keys(&edited, &all), ["tech_lead"]);
    let lead = all.iter().find(|p| p.builtin.as_deref() == Some("tech_lead")).unwrap();
    let tester = all.iter().find(|p| p.builtin.as_deref() == Some("tester")).unwrap();
    assert!(lead.instructions.contains(&av_core::presets::reference(tester.id)));

    // A segunda subida não muda nada, nem o Tech lead que o usuário editar agora.
    let edited = edit_all_presets(&path);
    assert_eq!(edited.len(), 7);
    let again = open_presets(&path).presets().unwrap();
    assert_eq!(changed_keys(&edited, &again), Vec::<String>::new());
    assert_eq!(again.len(), 7);
    std::fs::remove_file(&path).ok();
}

/// Um banco mais antigo recebe o que mudou desde a versão gravada nele.
#[tokio::test]
async fn banco_antigo_recebe_o_que_mudou_desde_a_versao_dele() {
    let every = ["implementer", "researcher", "reviewer", "tech_lead"];
    for (version, expected) in [("0", &every[..]), ("1", &every[1..]), ("2", &every[1..]), ("3", &every[3..]), ("4", &[])] {
        let path = database_before_new_builtins();
        let edited = edit_all_presets(&path);
        Store::open(&path).unwrap().set_setting("builtin_presets_version", version).unwrap();
        let all = open_presets(&path).presets().unwrap();
        assert_eq!(changed_keys(&edited, &all), expected, "versão {version}");
        assert_eq!(all.len(), 7, "versão {version}: os três novos chegam em qualquer uma");
        std::fs::remove_file(&path).ok();
    }
}

/// Uma versão anterior do app só olha a versão gravada: tem de ver uma que não é menor que a dela, e o registro por padrão fica.
#[tokio::test]
async fn voltar_de_versao_e_atualizar_de_novo_nao_reaplica_nem_duplica() {
    let path = database_before_new_builtins();
    drop(open_presets(&path));
    let store = Store::open(&path).unwrap();
    let version: u32 = store.setting("builtin_presets_version").unwrap().unwrap().parse().unwrap();
    assert!(version >= 3, "a versão anterior do app reaplicaria tudo");
    drop(store);
    // O usuário edita e apaga na versão anterior.
    let edited = edit_all_presets(&path);
    let gone = edited.iter().find(|p| p.builtin.as_deref() == Some("integrator")).unwrap();
    Store::open(&path).unwrap().delete_preset(gone.id).unwrap();
    let all = open_presets(&path).presets().unwrap();
    assert_eq!(all.len(), 6);
    assert_eq!(changed_keys(&edited, &all), ["integrator"], "só o apagado sumiu");

    // Um banco que já esteve numa versão mais nova que esta: nada volta atrás, nem no preset nem no registro.
    let store = Store::open(&path).unwrap();
    store.set_setting("builtin_presets_version", "99").unwrap();
    store.set_setting("builtin_presets_revisions", &received(&[("tech_lead", 99), ("do_futuro", 99)])).unwrap();
    drop(store);
    assert_eq!(open_presets(&path).presets().unwrap(), all);
    let store = Store::open(&path).unwrap();
    assert_eq!(store.setting("builtin_presets_version").unwrap().as_deref(), Some("99"));
    let kept: HashMap<String, u32> = serde_json::from_str(&store.setting("builtin_presets_revisions").unwrap().unwrap()).unwrap();
    assert_eq!((kept["tech_lead"], kept["do_futuro"]), (99, 99));
    std::fs::remove_file(&path).ok();
}

/// O nome é único, e o de um padrão novo pode já ser de um preset do usuário: o dele fica como está.
#[tokio::test]
async fn preset_do_usuario_com_o_nome_de_um_padrao_fica_intacto() {
    let path = database_before_new_builtins();
    let (tester, reviewer) = {
        let store = Store::open(&path).unwrap();
        let all = store.list_presets().unwrap();
        let old = all.iter().find(|p| p.builtin.as_deref() == Some("reviewer")).unwrap().clone();
        let own = |name: &str| av_core::Preset {
            id: Uuid::new_v4(), name: name.into(), builtin: None, avatar: None, instructions: "minhas".into(), ..old.clone()
        };
        let tester = own("testador");
        store.save_preset(&tester).unwrap();
        // Apagou o Revisor padrão e criou o dele, com o mesmo nome: a versão nova também não o adota.
        store.delete_preset(old.id).unwrap();
        let reviewer = own("Revisor");
        assert!(store.save_preset(&reviewer).unwrap());
        (tester, reviewer)
    };
    for _ in 0..2 {
        let all = open_presets(&path).presets().unwrap();
        for mine in [&tester, &reviewer] {
            assert_eq!(all.iter().find(|p| p.id == mine.id), Some(mine));
        }
        let new = all.iter().find(|p| p.builtin.as_deref() == Some("tester")).unwrap();
        assert_eq!(new.name, "Testador (padrão)");
        let lead = all.iter().find(|p| p.builtin.as_deref() == Some("tech_lead")).unwrap();
        assert!(lead.delegates_to.contains(&new.id) && !lead.delegates_to.contains(&tester.id));
        assert!(!all.iter().any(|p| p.builtin.as_deref() == Some("reviewer")));
        assert_eq!(all.len(), 8);
    }
    std::fs::remove_file(&path).ok();
}

/// Um banco de antes dos avatares: os presets padrão ganham a arte deles uma vez, sem mexer no que o usuário
/// escolheu nem nas instruções que ele mudou.
#[tokio::test]
async fn presets_padrao_antigos_ganham_a_arte_uma_vez() {
    let path = std::env::temp_dir().join(format!("av-avatars-{}.db", Uuid::new_v4()));
    let open = || Manager::with_binaries(Store::open(&path).unwrap(), HashMap::from([(AgentKind::ClaudeCode, fake_claude("true"))])).unwrap();
    let (reviewer, lead) = {
        let all = open().presets().unwrap();
        let get = |name: &str| all.iter().find(|p| p.name == name).unwrap().clone();
        (get("Revisor"), get("Tech lead"))
    };
    assert_eq!(reviewer.avatar, Some(av_core::Avatar::Art { id: "owl".into() }), "banco novo já nasce com a arte");
    let store = Store::open(&path).unwrap();
    store.set_setting("builtin_preset_avatars", "0").unwrap();
    let chosen = Some(av_core::Avatar::Icon { icon: "rocket".into(), color: "blue".into() });
    store.save_preset(&av_core::Preset { avatar: None, instructions: "minhas".into(), ..reviewer.clone() }).unwrap();
    store.save_preset(&av_core::Preset { avatar: chosen.clone(), ..lead.clone() }).unwrap();
    drop(store);

    let all = open().presets().unwrap();
    let by_id = |id: Uuid| all.iter().find(|p| p.id == id).unwrap().clone();
    assert_eq!(by_id(reviewer.id).avatar, Some(av_core::Avatar::Art { id: "owl".into() }));
    assert_eq!(by_id(reviewer.id).instructions, "minhas");
    assert_eq!(by_id(lead.id).avatar, chosen);
    // Feito uma vez: tirar o avatar depois não traz a arte de volta.
    let store = Store::open(&path).unwrap();
    store.save_preset(&av_core::Preset { avatar: None, ..by_id(reviewer.id) }).unwrap();
    drop(store);
    assert_eq!(open().presets().unwrap().into_iter().find(|p| p.id == reviewer.id).unwrap().avatar, None);
    std::fs::remove_file(&path).ok();
}

/// `delegate` com `review`: o revisor roda em total na worktree da subtarefa e acha o diff por `changes`.
#[tokio::test]
async fn revisor_roda_na_worktree_da_subtarefa_e_acha_o_diff() {
    use av_core::orchestration;
    let project = git_project();
    let mgr = manager(fake_claude(ORCHESTRATED));
    mgr.enable_orchestration("http://127.0.0.1:7317/mcp/");
    let lead = mgr
        .submit(TaskSpec { prompt: "espera".into(), cwd: project.display().to_string(), autonomy: Autonomy::Full, ..spec() })
        .unwrap();
    let work = mgr.delegate(lead.id, av_core::Delegation { isolated: Some(true), ..delegation("escreva") }).unwrap();
    wait_terminal(&mgr, work.id).await;

    let out = orchestration::call(
        &mgr,
        lead.id,
        "delegate",
        &serde_json::json!({ "agent": "claude", "prompt": "espera a revisão", "review": work.id.to_string()[..8] }),
    )
    .await
    .unwrap();
    let review = mgr.children(lead.id).unwrap().into_iter().find(|t| t.spec.review_of == Some(work.id)).expect(&out);
    assert_eq!(review.spec.cwd, mgr.get_task(work.id).unwrap().worktree.unwrap().dir);
    assert_eq!(review.spec.autonomy, Autonomy::Full);
    assert!(review.worktree.is_none() && Manager::uses_review(&review) && !mgr.can_delegate(&review));

    let diff = orchestration::changes(&mgr, review.id, &serde_json::json!({})).await.unwrap();
    assert!(diff.contains("feito.txt"), "{diff}");
    assert!(orchestration::changes(&mgr, review.id, &serde_json::json!({ "path": "feito.txt" })).await.is_ok());
    assert!(orchestration::changes(&mgr, review.id, &serde_json::json!({ "path": "outro" })).await.is_err());
    // Só quem revisa alcança o diff, e ninguém escolhe uma tarefa de fora ao enviar.
    assert!(orchestration::changes(&mgr, lead.id, &serde_json::json!({})).await.is_err());
    let invalid = |r: Result<av_core::Task, av_core::ManagerError>| matches!(r, Err(av_core::ManagerError::Invalid(_)));
    assert!(invalid(mgr.submit(TaskSpec { review_of: Some(work.id), ..spec() })));
    let other = mgr.submit(TaskSpec { prompt: "espera".into(), autonomy: Autonomy::Full, ..spec() }).unwrap();
    assert!(invalid(mgr.delegate(other.id, av_core::Delegation { review: Some(work.id), ..delegation("x") })));
    // Sem worktree não há o que revisar.
    assert!(invalid(mgr.delegate(lead.id, av_core::Delegation { review: Some(review.id), ..delegation("x") })));
    mgr.cancel(other.id).unwrap();
    mgr.cancel(lead.id).unwrap();
}

/// Mesclar e descartar removem a worktree: com um revisor dela na fila ou rodando lá dentro, os dois recusam e a
/// pasta fica; quando ele para, passam.
#[tokio::test]
async fn mesclar_e_descartar_esperam_o_revisor_que_roda_na_worktree() {
    let project = git_project();
    let limits = av_core::Limits { max_active: 1, ..av_core::Limits::default() };
    let mgr = Manager::with_limits(Store::in_memory().unwrap(), HashMap::from([(AgentKind::ClaudeCode, fake_claude(ORCHESTRATED))]), limits).unwrap();
    mgr.enable_orchestration("http://127.0.0.1:7317/mcp/");
    let lead = mgr
        .submit(TaskSpec { prompt: "espera".into(), cwd: project.display().to_string(), autonomy: Autonomy::Full, ..spec() })
        .unwrap();
    let work = mgr.delegate(lead.id, av_core::Delegation { isolated: Some(true), ..delegation("escreva") }).unwrap();
    assert_eq!(wait_terminal(&mgr, work.id).await.status, TaskStatus::Review);
    let dir = PathBuf::from(mgr.get_task(work.id).unwrap().worktree.unwrap().dir);
    // Uma irmã ocupa a única vaga: o revisor espera na fila.
    let busy = mgr.delegate(lead.id, av_core::Delegation { isolated: Some(false), ..delegation("espera") }).unwrap();
    running(&mgr, busy.id).await;
    let review = mgr.delegate(lead.id, av_core::Delegation { review: Some(work.id), ..delegation("espera a revisão") }).unwrap();
    assert_eq!(mgr.get_task(review.id).unwrap().status, TaskStatus::Queued);

    let refused = |mgr: Manager| async move {
        for result in [mgr.merge_worktree(work.id).await, mgr.discard_worktree(work.id).await] {
            let err = result.unwrap_err().to_string();
            assert!(err.contains("um revisor ainda roda nesta worktree"), "{err}");
        }
    };
    refused(mgr.clone()).await;
    assert!(dir.exists());
    // Rodando, também.
    mgr.cancel(busy.id).unwrap();
    running(&mgr, review.id).await;
    refused(mgr.clone()).await;
    // Apagar a revisada levaria a worktree junto: também espera o revisor, que não é subtarefa dela.
    let err = mgr.delete_task(work.id).unwrap_err().to_string();
    assert!(err.contains("um revisor ainda roda na worktree"), "{err}");
    assert!(dir.exists());
    assert_eq!(mgr.get_task(work.id).unwrap().worktree.unwrap().state, av_core::WorktreeState::Active);

    // Parado o revisor, a worktree é mesclada.
    mgr.cancel(review.id).unwrap();
    wait_terminal(&mgr, review.id).await;
    let merged = mgr.merge_worktree(work.id).await.unwrap();
    assert_eq!(merged.worktree.unwrap().state, av_core::WorktreeState::Merged);
    assert!(project.join("feito.txt").exists());
    mgr.cancel(lead.id).unwrap();
    wait_terminal(&mgr, lead.id).await;
    cleanup(project);
}

/// `delegate` com `preset` e outro `agent`: modelo e esforço do preset são do agent dele e ficam de fora; o que o
/// pedido traz vale sempre.
#[tokio::test]
async fn delegar_preset_com_outro_agent_nao_herda_modelo_nem_esforco() {
    let dir = plain_dir();
    let bin = fake_claude(ORCHESTRATED);
    let bins = HashMap::from([(AgentKind::ClaudeCode, bin.clone()), (AgentKind::Codex, bin)]);
    let mgr = Manager::with_binaries(Store::in_memory().unwrap(), bins).unwrap();
    let preset = mgr.create_preset(av_core::PresetInput { effort: Some("high".into()), ..preset_input("Poeta") }).unwrap();
    let parent = mgr
        .submit(TaskSpec { prompt: "espera".into(), cwd: dir.display().to_string(), autonomy: Autonomy::Full, ..spec() })
        .unwrap();
    running(&mgr, parent.id).await;
    let ask = |agent: Option<AgentKind>, model: Option<&str>| {
        let request = av_core::Delegation { preset: Some(preset.name.clone()), agent, model: model.map(Into::into), ..delegation("espera") };
        let child = mgr.delegate(parent.id, request).unwrap();
        (child.spec.agent, child.spec.model, child.spec.effort)
    };
    let (haiku, high) = (Some("haiku".to_owned()), Some("high".to_owned()));
    // O agent do próprio preset, dito ou não, herda.
    assert_eq!(ask(None, None), (AgentKind::ClaudeCode, haiku.clone(), high.clone()));
    assert_eq!(ask(Some(AgentKind::ClaudeCode), None), (AgentKind::ClaudeCode, haiku, high));
    // Outro agent, não; o modelo pedido vale.
    assert_eq!(ask(Some(AgentKind::Codex), None), (AgentKind::Codex, None, None));
    assert_eq!(ask(Some(AgentKind::Codex), Some("gpt-x")), (AgentKind::Codex, Some("gpt-x".to_owned()), None));
    mgr.cancel(parent.id).unwrap();
    wait_terminal(&mgr, parent.id).await;
    cleanup(dir);
}

/// `delegate` com `level`: a CLI, o modelo e o esforço saem da configuração do usuário, e o que o pedido escreve vale.
#[tokio::test]
async fn delegar_por_nivel_usa_quem_o_usuario_escolheu_para_ele() {
    use av_core::orchestration::call;
    use serde_json::{Value, json};

    let dir = plain_dir();
    let bin = fake_claude(ORCHESTRATED);
    let bins = HashMap::from([(AgentKind::ClaudeCode, bin.clone()), (AgentKind::Codex, bin)]);
    let mgr = Manager::with_binaries(Store::in_memory().unwrap(), bins).unwrap();
    let mut levels = mgr.model_levels().unwrap();
    levels.light = av_core::levels::LevelTarget { agent: AgentKind::Codex, model: Some("barato".into()), effort: Some("low".into()) };
    mgr.save_model_levels(levels).unwrap();
    let preset = mgr.create_preset(preset_input("Poeta")).unwrap();
    let parent = mgr
        .submit(TaskSpec { prompt: "espera".into(), cwd: dir.display().to_string(), autonomy: Autonomy::Full, ..spec() })
        .unwrap();
    running(&mgr, parent.id).await;

    let listed: Value = serde_json::from_str(&call(&mgr, parent.id, "list_agents", &json!({})).await.unwrap()).unwrap();
    assert_eq!((&listed["levels"][0]["level"], &listed["levels"][0]["model"]), (&json!("light"), &json!("barato")));
    assert_eq!((&listed["levels"][2]["level"], &listed["levels"][2]["model"]), (&json!("strong"), &json!("opus")));
    assert!(listed["agents"][0]["models"].is_null() || listed["agents"][0]["models"].is_u64());
    let detailed: Value = serde_json::from_str(&call(&mgr, parent.id, "list_agents", &json!({ "agent": "claude" })).await.unwrap()).unwrap();
    assert!(detailed["models"].is_array() && detailed["presets"].is_null());

    let ask = async |args: Value| {
        let mut args = args;
        args["prompt"] = json!("espera");
        let created: Value = serde_json::from_str(&call(&mgr, parent.id, "delegate", &args).await?).unwrap();
        let spec = mgr.get_task(created["id"].as_str().unwrap().parse().unwrap()).unwrap().spec;
        Ok::<_, String>((spec.agent, spec.model, spec.effort))
    };
    let some = |text: &str| Some(text.to_owned());
    assert_eq!(ask(json!({ "level": "light" })).await.unwrap(), (AgentKind::Codex, some("barato"), some("low")));
    // O modelo escrito vale, e o esforço do nível, escolhido para outro modelo, sai.
    assert_eq!(ask(json!({ "level": "light", "model": "outro" })).await.unwrap(), (AgentKind::Codex, some("outro"), None));
    assert_eq!(ask(json!({ "level": "strong" })).await.unwrap(), (AgentKind::ClaudeCode, some("opus"), None));
    // O que não dá para atender é recusado, em vez de rodar noutro modelo.
    for (args, why) in [
        (json!({ "level": "leve" }), "nível inválido"),
        (json!({ "level": "light", "agent": "claude" }), "tire a CLI ou o nível"),
        (json!({ "level": "light", "preset": preset.name }), "não os dois"),
    ] {
        let error = ask(args).await.unwrap_err();
        assert!(error.contains(why), "{error}");
    }
    mgr.cancel(parent.id).unwrap();
    wait_terminal(&mgr, parent.id).await;
    cleanup(dir);
}

#[tokio::test]
async fn tarefa_copia_o_preset_e_so_delega_para_quem_ele_libera() {
    let dir = plain_dir();
    // Devolve os argumentos como resposta e fica rodando se o prompt pedir.
    let bin = fake_claude(
        r#"read prompt
case "$prompt" in *espera*) sleep 30 ;; esac
printf '{"type":"result","subtype":"success","is_error":false,"result":"%s","total_cost_usd":0.4}\n' "$(echo "$@" | tr -d '"\\' | tr '\n' ' ')""#,
    );
    let mgr = manager(bin);
    mgr.enable_orchestration("http://127.0.0.1:7317/mcp");
    let mut saved = serde_json::to_value(preset_input("Poeta")).unwrap();
    saved["max_cost_usd"] = serde_json::json!(0.01);
    let worker = mgr.create_preset(serde_json::from_value(saved).unwrap()).unwrap();
    assert!(serde_json::to_value(&worker).unwrap().get("max_cost_usd").is_none());
    let other = mgr.create_preset(preset_input("Crítico")).unwrap();
    let boss = mgr
        .create_preset(av_core::PresetInput { delegates_to: vec![worker.id], ..preset_input("Chefe") })
        .unwrap();
    let from = |preset: &av_core::Preset, prompt: &str| TaskSpec {
        prompt: prompt.into(),
        cwd: dir.display().to_string(),
        autonomy: preset.autonomy,
        role: Some("ignorada".into()),
        preset_id: Some(preset.id),
        ..spec()
    };

    // A função vira o nome do preset; as instruções vão para a CLI.
    let solo = mgr.submit(from(&worker, "oi")).unwrap();
    assert_eq!(solo.spec.role.as_deref(), Some("Poeta"));
    assert_eq!(solo.spec.delegates_to.as_deref(), Some(&[][..]));
    let args = wait_terminal(&mgr, solo.id).await.summary.unwrap();
    assert!(args.contains("Responda sempre em versos."), "{args}");
    assert!(!args.contains("--max-budget-usd"), "{args}");
    // O MCP vem pelas perguntas ao usuário; delegar, não.
    assert!(!mgr.can_delegate(&mgr.get_task(solo.id).unwrap()), "preset sem ninguém para delegar");

    // Editar o preset não muda a tarefa.
    mgr.update_preset(worker.id, av_core::PresetInput { instructions: "Outra coisa.".into(), ..preset_input("Poeta") }).unwrap();
    assert_eq!(mgr.get_task(solo.id).unwrap().spec.instructions, solo.spec.instructions);

    // O chefe só delega para o preset liberado, e a subtarefa sai com a configuração dele.
    let parent = mgr.submit(from(&boss, "espera")).unwrap();
    let by_name = |name: &str| av_core::Delegation { preset: Some(name.into()), agent: None, ..delegation("oi") };
    let child = mgr.delegate(parent.id, by_name("poeta")).unwrap();
    assert_eq!(child.spec.preset_id, Some(worker.id));
    assert_eq!(child.spec.role.as_deref(), Some("Poeta"));
    assert_eq!(child.spec.model.as_deref(), Some("haiku"));
    assert_eq!(child.spec.instructions.as_deref(), Some("Outra coisa."));
    assert!(child.worktree.is_none());
    assert!(matches!(mgr.delegate(parent.id, by_name("Crítico")), Err(av_core::ManagerError::Invalid(_))));
    assert!(matches!(mgr.delegate(parent.id, delegation("oi")), Err(av_core::ManagerError::Invalid(_))));
    assert_eq!(mgr.delegable_presets(&parent).unwrap().len(), 1);

    // Tarefa livre delega para qualquer preset ou agent; preset desconhecido é recusado.
    let free = mgr
        .submit(TaskSpec { prompt: "espera".into(), cwd: dir.display().to_string(), autonomy: Autonomy::Full, ..spec() })
        .unwrap();
    assert_eq!(mgr.delegate(free.id, by_name("Crítico")).unwrap().spec.preset_id, Some(other.id));
    mgr.delegate(free.id, delegation("oi")).unwrap();
    assert!(matches!(mgr.delegate(free.id, by_name("ninguém")), Err(av_core::ManagerError::Invalid(_))));
    assert!(matches!(mgr.submit(TaskSpec { preset_id: Some(Uuid::new_v4()), ..spec() }), Err(av_core::ManagerError::PresetNotFound(_))));

    // Apagado o preset, o reenvio usa o que a tarefa tinha copiado.
    mgr.delete_preset(worker.id).unwrap();
    let again = mgr.retry(solo.id).unwrap();
    assert_eq!((again.spec.preset_id, again.spec.role.as_deref()), (None, Some("Poeta")));
    assert_eq!(again.spec.instructions.as_deref(), Some("Responda sempre em versos."));

    for id in [parent.id, free.id] {
        mgr.cancel(id).unwrap();
        wait_terminal(&mgr, id).await;
    }
    cleanup(dir);
}

#[tokio::test]
async fn fila_por_projeto_segura_a_segunda_tarefa_ate_liberar_a_vaga() {
    let bin = fake_claude(
        r#"read prompt
sleep 0.4
echo "{\"type\":\"result\",\"subtype\":\"success\",\"is_error\":false,\"result\":\"ok: $prompt\"}""#,
    );
    let bins = HashMap::from([(AgentKind::ClaudeCode, bin)]);
    let limits = av_core::Limits { max_running: Some(1), ..av_core::Limits::default() };
    let mgr = Manager::with_limits(Store::in_memory().unwrap(), bins, limits).unwrap();
    let dir = std::env::temp_dir().join(format!("av-fila-{}", Uuid::new_v4()));
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    mgr.add_project(&dir.display().to_string(), None).unwrap();
    let other = std::env::temp_dir().join(format!("av-fila-outro-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&other).unwrap();
    let at = |path: &std::path::Path, prompt: &str| TaskSpec { cwd: path.display().to_string(), prompt: prompt.into(), ..spec() };

    let a = mgr.submit(at(&dir, "a")).unwrap();
    // Subpasta do mesmo projeto disputa a mesma vaga; outra pasta não.
    let b = mgr.submit(at(&dir.join("sub"), "b")).unwrap();
    let c = mgr.submit(at(&dir, "c")).unwrap();
    let elsewhere = mgr.submit(at(&other, "x")).unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(mgr.get_task(a.id).unwrap().status, TaskStatus::Running);
    assert_eq!(mgr.get_task(b.id).unwrap().status, TaskStatus::Queued);
    assert_eq!(mgr.get_task(elsewhere.id).unwrap().status, TaskStatus::Running);

    // Cancelar quem espera tira da fila sem rodar.
    mgr.cancel(c.id).unwrap();
    let cancelled = wait_terminal(&mgr, c.id).await;
    assert_eq!(cancelled.status, TaskStatus::Cancelled);
    assert!(cancelled.started_at.is_none());

    let done_a = wait_terminal(&mgr, a.id).await;
    let done_b = wait_terminal(&mgr, b.id).await;
    assert_eq!(done_b.status, TaskStatus::Completed);
    assert!(done_b.started_at.unwrap() >= done_a.finished_at.unwrap());
    wait_terminal(&mgr, elsewhere.id).await;
    cleanup(dir);
    std::fs::remove_dir_all(other).ok();
}

fn stored(id: Uuid, finished: &str, parent: Option<Uuid>, worktree: Option<serde_json::Value>) -> av_core::Task {
    serde_json::from_value(serde_json::json!({
        "id": id, "agent": "claude_code", "prompt": "antiga", "cwd": "/tmp", "status": "completed",
        "created_at": finished, "started_at": finished, "finished_at": finished, "exit_code": 0,
        "session_id": null, "cost_usd": null, "summary": null, "retry_of": null,
        "parent_id": parent, "root_id": parent, "worktree": worktree,
    }))
    .unwrap()
}

#[tokio::test]
async fn limpeza_apaga_tarefas_antigas_com_subtarefas_e_poupa_revisao() {
    let store = Store::in_memory().unwrap();
    let (old, child, review, recent) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
    store.save_task(&stored(old, "2026-01-01T00:00:00Z", None, None)).unwrap();
    store.save_task(&stored(child, "2026-01-01T00:00:00Z", Some(old), None)).unwrap();
    let wt = serde_json::json!({
        "repo": "/nao/existe", "name": "x", "path": "/nao/existe/wt", "dir": "/nao/existe/wt",
        "branch": "av/x", "base": "abc", "state": "active"
    });
    let mut reviewed = stored(review, "2026-01-01T00:00:00Z", None, Some(wt));
    reviewed.status = TaskStatus::Review;
    store.save_task(&reviewed).unwrap();
    // Sem assentar, nem a limpeza com revisão leva.
    let mut waiting = stored(Uuid::new_v4(), "2026-01-01T00:00:00Z", None, None);
    waiting.status = TaskStatus::Waiting;
    store.save_task(&waiting).unwrap();
    store.save_task(&stored(recent, &chrono::Utc::now().to_rfc3339(), None, None)).unwrap();
    let mgr = Manager::with_binaries(store, HashMap::new()).unwrap();

    let dry = mgr.prune(30, false, true).unwrap();
    assert_eq!((dry.tasks, dry.subtasks, dry.dry_run), (1, 1, true));
    assert!(mgr.get_task(old).is_ok());

    let done = mgr.prune(30, false, false).unwrap();
    assert_eq!((done.tasks, done.subtasks, done.skipped), (1, 1, 0));
    assert!(mgr.get_task(old).is_err());
    assert!(mgr.get_task(child).is_err());
    assert!(mgr.get_task(review).is_ok());
    assert!(mgr.get_task(recent).is_ok());
    assert_eq!(mgr.prune(30, true, true).unwrap().tasks, 1);
    // Um número de dias além da faixa das datas não derruba o daemon.
    assert_eq!(mgr.prune(u32::MAX, true, true).unwrap().tasks, 0);
    assert!(matches!(mgr.prune(0, false, true), Err(av_core::ManagerError::Invalid(_))));
}

#[tokio::test]
async fn limpeza_sem_revisao_poupa_a_tarefa_com_subtarefa_por_revisar() {
    let store = Store::in_memory().unwrap();
    let (parent, child) = (Uuid::new_v4(), Uuid::new_v4());
    store.save_task(&stored(parent, "2026-01-01T00:00:00Z", None, None)).unwrap();
    let mut waiting_review = stored(child, "2026-01-01T00:00:00Z", Some(parent), None);
    waiting_review.status = TaskStatus::Review;
    store.save_task(&waiting_review).unwrap();
    let mgr = Manager::with_binaries(store, HashMap::new()).unwrap();

    assert_eq!(mgr.prune(30, false, true).unwrap().tasks, 0);
    let done = mgr.prune(30, false, false).unwrap();
    assert_eq!((done.tasks, done.subtasks, done.skipped), (0, 0, 0));
    assert!(mgr.get_task(parent).is_ok() && mgr.get_task(child).is_ok());

    let done = mgr.prune(30, true, false).unwrap();
    assert_eq!((done.tasks, done.subtasks), (1, 1));
}

#[tokio::test]
async fn reinicio_nao_repete_o_pedido_original_da_subtarefa_que_ja_recebeu_outra_mensagem() {
    let store = Store::in_memory().unwrap();
    let (parent, child) = (Uuid::new_v4(), Uuid::new_v4());
    store.save_task(&stored(parent, "2026-01-01T00:00:00Z", None, None)).unwrap();
    // Cancelada ainda na fila, recebeu uma mensagem e voltou a esperar: o pedido da vez não é mais o `prompt`.
    let mut task = stored(child, "2026-01-01T00:00:00Z", Some(parent), None);
    task.status = TaskStatus::Queued;
    (task.started_at, task.finished_at, task.turns) = (None, None, 2);
    store.save_task(&task).unwrap();

    let mgr = Manager::with_binaries(store, HashMap::new()).unwrap();
    let after = mgr.get_task(child).unwrap();
    assert_eq!(after.status, TaskStatus::Failed, "interrompida, para o usuário reenviar");
    assert_eq!(mgr.resume_scheduled().unwrap(), 0);
}

#[tokio::test]
async fn encadeada_roda_depois_de_uma_anterior_em_revisao() {
    let project = git_project();
    let mgr = manager(fake_claude(WRITES_FILE));
    let first = mgr.submit(TaskSpec { cwd: project.display().to_string(), isolated: true, ..spec() }).unwrap();
    let second = mgr.submit(TaskSpec { after: Some(first.id), ..spec() }).unwrap();
    assert_eq!(wait_terminal(&mgr, first.id).await.status, TaskStatus::Review);
    assert_eq!(wait_terminal(&mgr, second.id).await.status, TaskStatus::Completed);
    cleanup(project);
}

#[tokio::test]
async fn falha_com_worktree_aberta_continua_falha_ao_descartar() {
    let project = git_project();
    let mgr = manager(fake_claude("cat >/dev/null\nexit 1"));
    let task = mgr.submit(TaskSpec { cwd: project.display().to_string(), isolated: true, ..spec() }).unwrap();
    assert_eq!(wait_terminal(&mgr, task.id).await.status, TaskStatus::Failed);
    assert_eq!(mgr.discard_worktree(task.id).await.unwrap().status, TaskStatus::Failed);
    cleanup(project);
}

#[tokio::test]
async fn tarefa_esperando_subtarefas_aceita_mensagem_mas_nao_conta_como_terminada() {
    let dir = plain_dir();
    let bin = fake_claude(ORCHESTRATED);
    let store = Store::in_memory().unwrap();
    let waiting = Uuid::new_v4();
    let wt = serde_json::json!({
        "repo": "/nao/existe", "name": "x", "path": "/nao/existe/wt", "dir": dir.display().to_string(),
        "branch": "av/x", "base": "abc", "state": "active"
    });
    let mut task = stored(waiting, "2026-11-24T10:00:00Z", None, Some(wt));
    task.status = TaskStatus::Waiting;
    task.session_id = Some("sessao".into());
    store.save_task(&task).unwrap();
    let mgr = Manager::with_binaries(store, HashMap::from([(AgentKind::ClaudeCode, bin)])).unwrap();
    // A subida do daemon não mexe nela: nenhuma CLI morreu.
    assert_eq!(mgr.get_task(waiting).unwrap().status, TaskStatus::Waiting);

    let next = mgr.submit(TaskSpec { prompt: "depois".into(), after: Some(waiting), ..spec() }).unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(mgr.get_task(next.id).unwrap().status, TaskStatus::Queued, "`after` espera o trabalho acabar");
    let pending = mgr.wait_tasks(&[waiting], Duration::from_millis(50)).await.unwrap();
    assert_eq!(pending[0].status, TaskStatus::Waiting);
    for refused in [mgr.merge_worktree(waiting).await, mgr.discard_worktree(waiting).await] {
        assert!(matches!(refused, Err(av_core::ManagerError::Invalid(m)) if m.contains("subtarefas")));
    }

    // A CLI está fechada: a mensagem sai na hora e reabre o turno.
    let sent = mgr.send_message(waiting, "siga".into()).unwrap();
    assert_eq!((sent.status, sent.turns), (TaskStatus::Queued, 2));
    assert_eq!(wait_turns(&mgr, waiting, 2).await.status, TaskStatus::Review);
    assert_eq!(wait_terminal(&mgr, next.id).await.status, TaskStatus::Completed);
    cleanup(dir);
}

#[tokio::test]
async fn subtarefa_esperando_nao_ocupa_vaga_da_arvore() {
    let dir = plain_dir();
    let store = Store::in_memory().unwrap();
    let parent = Uuid::new_v4();
    for status in [TaskStatus::Waiting, TaskStatus::Blocked, TaskStatus::Waiting, TaskStatus::Waiting, TaskStatus::Waiting, TaskStatus::Waiting] {
        let mut child = stored(Uuid::new_v4(), "2026-11-24T10:00:00Z", Some(parent), None);
        child.status = status;
        store.save_task(&child).unwrap();
    }
    let mut root = stored(parent, "2026-11-24T09:00:00Z", None, None);
    root.spec.cwd = dir.display().to_string();
    root.spec.prompt = "espera".into();
    root.spec.autonomy = Autonomy::Full;
    root.session_id = Some("sessao".into());
    store.save_task(&root).unwrap();
    // Menos vagas que as seis que esperam: se contassem, a nova não abriria.
    let limits = av_core::Limits { max_active: 4, ..av_core::Limits::default() };
    let mgr = Manager::with_limits(store, HashMap::from([(AgentKind::ClaudeCode, fake_claude(ORCHESTRATED))]), limits).unwrap();
    mgr.send_message(parent, "espera".into()).unwrap();
    let child = mgr.delegate(parent, delegation("rápida")).unwrap();
    wait_terminal(&mgr, child.id).await;
    mgr.cancel(parent).unwrap();
    wait_terminal(&mgr, parent).await;
    cleanup(dir);
}

/// Responde com os argumentos que recebeu.
const ECHO_ARGS: &str = r#"read prompt
echo "{\"type\":\"result\",\"subtype\":\"success\",\"is_error\":false,\"result\":\"args: $(echo "$*" | tr '\n' ' ' | tr -d '"' | sed 's/\\/\\\\/g')\"}""#;

/// Um `Manager` com a pasta do Claude Code em `home` e as sessões `sess-code` (em Code Mode) e `sess-comum`.
fn with_code_mode_sessions(home: &std::path::Path, bin: PathBuf) -> Manager {
    let dir = home.join("projects/-projeto");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("sess-code.jsonl"), "{\"type\":\"repl-mode\",\"replMode\":true,\"sessionId\":\"sess-code\"}\n").unwrap();
    std::fs::write(dir.join("sess-comum.jsonl"), "{\"type\":\"user\",\"sessionId\":\"sess-comum\"}\n").unwrap();
    let mgr = manager(bin);
    mgr.set_session_homes(av_core::sessions::Homes {
        claude: vec![home.to_owned()], codex: home.join("codex"), omp: home.join("omp"), agy: home.join("agy"),
    });
    mgr
}

fn code_mode_arg(on: bool) -> String {
    format!("CLAUDE_CODE_EXPERIMENTAL_CODE_MODE:{}", u8::from(on))
}

#[tokio::test]
async fn sessao_retomada_segue_o_proprio_code_mode_seja_qual_for_a_opcao() {
    let home = tempfile::tempdir().unwrap();
    let mgr = with_code_mode_sessions(home.path(), fake_claude(ECHO_ARGS));
    for enabled in [false, true] {
        mgr.set_code_mode(enabled).unwrap();
        for (session, on) in [("sess-code", true), ("sess-comum", false)] {
            let task = mgr.continue_session(spec(), session.into()).unwrap();
            let args = wait_terminal(&mgr, task.id).await.summary.unwrap();
            assert!(args.contains(&code_mode_arg(on)), "opção {enabled}, {session}: {args}");
        }
    }
}

#[tokio::test]
async fn sessao_nova_do_claude_segue_a_opcao_do_code_mode() {
    let mgr = manager(fake_claude(ECHO_ARGS));
    assert!(!mgr.code_mode().unwrap().enabled);
    let run = async |spec: TaskSpec| wait_terminal(&mgr, mgr.submit(spec).unwrap().id).await.summary.unwrap();
    let args = run(spec()).await;
    assert!(args.contains(&code_mode_arg(false)), "{args}");

    assert!(mgr.set_code_mode(true).unwrap().enabled);
    let args = run(spec()).await;
    assert!(args.contains(&code_mode_arg(true)), "{args}");
    let args = run(TaskSpec { autonomy: Autonomy::ReadOnly, ..spec() }).await;
    assert!(args.contains(&code_mode_arg(true)) && args.contains("--tools Read,Grep,Glob"), "{args}");
    // A prévia mostra o mesmo comando, e as outras CLIs não têm o modo.
    assert!(mgr.preview(spec()).unwrap().args.iter().any(|a| a.contains("CODE_MODE\":\"1")));
    assert!(AgentKind::ALL.into_iter().all(|a| mgr.new_session_code_mode(a) == (a == AgentKind::ClaudeCode)));

    mgr.set_code_mode(false).unwrap();
    let args = run(spec()).await;
    assert!(args.contains(&code_mode_arg(false)), "{args}");
}

#[tokio::test]
async fn code_mode_conta_os_settings_que_o_desligam() {
    let home = tempfile::tempdir().unwrap();
    let mgr = with_code_mode_sessions(home.path(), fake_claude(ECHO_ARGS));
    let file = home.path().join("settings.json");
    for (value, blocks) in [("0", true), ("1", false)] {
        std::fs::write(&file, format!(r#"{{"env":{{"CLAUDE_CODE_EXPERIMENTAL_CODE_MODE":"{value}"}}}}"#)).unwrap();
        let blocked = mgr.code_mode().unwrap().blocked_by;
        assert_eq!(blocked, if blocks { vec![file.display().to_string()] } else { vec![] });
    }
}

#[tokio::test]
async fn continuar_sessao_local_retoma_no_primeiro_turno() {
    let bin = fake_claude(
        r#"read prompt
echo "{\"type\":\"result\",\"subtype\":\"success\",\"is_error\":false,\"result\":\"args: $(echo "$*" | tr '\n' ' ' | tr -d '"' | sed 's/\\/\\\\/g')\"}""#,
    );
    let mgr = manager(bin);
    let task = mgr
        .continue_session(TaskSpec { isolated: true, ..spec() }, "sess-local".into())
        .unwrap();
    assert_eq!(task.session_id.as_deref(), Some("sess-local"));
    assert!(!task.spec.isolated);
    let done = wait_terminal(&mgr, task.id).await;
    assert!(done.summary.unwrap().contains("--resume sess-local"));
    assert!(matches!(mgr.continue_session(spec(), " ".into()), Err(av_core::ManagerError::Invalid(_))));
}

#[tokio::test]
async fn versao_da_cli_vem_do_version_e_falha_explica() {
    let mgr = manager(fake_claude(r#"[ "$1" = "--version" ] && echo "  " && echo "2.1.0 (Claude Code)""#));
    assert_eq!(mgr.agent_version(AgentKind::ClaudeCode, false).await.unwrap(), "2.1.0 (Claude Code)");
    let broken = manager(fake_claude("echo quebrado >&2; exit 3"));
    let err = broken.agent_version(AgentKind::ClaudeCode, false).await.unwrap_err().to_string();
    assert!(err.contains("falhou") && err.contains("quebrado"), "{err}");
}

#[tokio::test]
async fn tarefa_encadeada_espera_a_anterior_e_desiste_se_ela_falhar() {
    let bin = fake_claude(
        r#"read prompt
case "$prompt" in falha*) exit 1;; esac
sleep 0.3
echo "{\"type\":\"result\",\"subtype\":\"success\",\"is_error\":false,\"result\":\"ok: $prompt\"}""#,
    );
    let mgr = manager(bin);
    let first = mgr.submit(TaskSpec { prompt: "primeira".into(), ..spec() }).unwrap();
    let second = mgr.submit(TaskSpec { prompt: "segunda".into(), after: Some(first.id), ..spec() }).unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(mgr.get_task(second.id).unwrap().status, TaskStatus::Queued);
    let done_first = wait_terminal(&mgr, first.id).await;
    let done_second = wait_terminal(&mgr, second.id).await;
    assert_eq!(done_second.status, TaskStatus::Completed);
    assert!(done_second.started_at.unwrap() >= done_first.finished_at.unwrap());

    // Anterior falha: a encadeada é cancelada sem rodar.
    let bad = mgr.submit(TaskSpec { prompt: "falha".into(), ..spec() }).unwrap();
    let chained = mgr.submit(TaskSpec { prompt: "depois".into(), after: Some(bad.id), ..spec() }).unwrap();
    let skipped = wait_terminal(&mgr, chained.id).await;
    assert_eq!(skipped.status, TaskStatus::Cancelled);
    assert!(skipped.started_at.is_none());
    assert!(skipped.summary.unwrap().contains("não terminou com sucesso"));
    // Não dá para encadear numa tarefa que já falhou, nem numa que não existe.
    assert!(matches!(
        mgr.submit(TaskSpec { after: Some(bad.id), ..spec() }),
        Err(av_core::ManagerError::Invalid(_))
    ));
    assert!(matches!(
        mgr.submit(TaskSpec { after: Some(Uuid::new_v4()), ..spec() }),
        Err(av_core::ManagerError::NotFound(_))
    ));
    // Reenviar não espera de novo.
    assert_eq!(mgr.retry(chained.id).unwrap().spec.after, None);
}

#[tokio::test]
async fn indice_de_arquivos_respeita_o_gitignore_e_inclui_novos() {
    let dir = git_project();
    std::fs::write(dir.join(".gitignore"), "segredo.txt\nbuild/\n").unwrap();
    std::fs::write(dir.join("segredo.txt"), "x").unwrap();
    std::fs::create_dir_all(dir.join("build")).unwrap();
    std::fs::write(dir.join("build/saida.js"), "x").unwrap();
    std::fs::create_dir_all(dir.join("src/ui")).unwrap();
    std::fs::write(dir.join("src/ui/botao.tsx"), "x").unwrap();
    let mgr = manager(fake_claude("true"));
    let project = mgr.add_project(&dir.display().to_string(), None).unwrap();
    let (files, truncated) = mgr.project_file_index(project.id).await.unwrap();
    assert!(!truncated);
    assert_eq!(files, vec![".gitignore", "a.txt", "src/ui/botao.tsx"]);

    // Vale o que está na pasta, seja qual for o estado no índice: novo já adicionado, tirado dele (e agora ignorado) e apagado.
    let git = |args: &[&str]| assert!(std::process::Command::new("git").arg("-C").arg(&dir).args(args).output().unwrap().status.success());
    std::fs::write(dir.join("novo.txt"), "x").unwrap();
    std::fs::write(dir.join("sai.txt"), "x").unwrap();
    git(&["add", "novo.txt", "src", "sai.txt"]);
    std::fs::remove_file(dir.join("sai.txt")).unwrap();
    git(&["rm", "-q", "--cached", "a.txt"]);
    assert_eq!(mgr.project_file_index(project.id).await.unwrap().0, vec![".gitignore", "a.txt", "novo.txt", "src/ui/botao.tsx"]);
    std::fs::write(dir.join(".gitignore"), "segredo.txt\nbuild/\na.txt\n").unwrap();
    assert_eq!(mgr.project_file_index(project.id).await.unwrap().0, vec![".gitignore", "novo.txt", "src/ui/botao.tsx"]);

    // Fora de um repositório: varredura que pula pastas ocultas e de dependências.
    let plain = std::env::temp_dir().join(format!("av-plain-{}", Uuid::new_v4()));
    std::fs::create_dir_all(plain.join("node_modules/x")).unwrap();
    std::fs::create_dir_all(plain.join(".cache")).unwrap();
    std::fs::write(plain.join("node_modules/x/i.js"), "x").unwrap();
    std::fs::write(plain.join(".cache/c"), "x").unwrap();
    std::fs::write(plain.join("leia.md"), "x").unwrap();
    let other = mgr.add_project(&plain.display().to_string(), None).unwrap();
    assert_eq!(mgr.project_file_index(other.id).await.unwrap().0, vec!["leia.md"]);
    cleanup(dir);
    std::fs::remove_dir_all(plain).ok();
}

async fn wait_turns(mgr: &Manager, id: Uuid, turns: u32) -> av_core::Task {
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let task = mgr.get_task(id).unwrap();
            if task.turns >= turns && task.status.is_settled() {
                return task;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("o turno não terminou a tempo")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn delegacoes_em_paralelo_respeitam_o_limite_da_arvore() {
    let dir = plain_dir();
    let mgr = manager(fake_claude(ORCHESTRATED));
    let parent = mgr
        .submit(TaskSpec { prompt: "espera".into(), cwd: dir.display().to_string(), autonomy: Autonomy::Full, ..spec() })
        .unwrap();
    let limit = mgr.limits().max_active;
    // O agent chama a ferramenta várias vezes de uma vez: todas entram, e só `limit` abrem.
    let calls: Vec<_> = (0..limit * 4)
        .map(|_| {
            let mgr = mgr.clone();
            tokio::task::spawn_blocking(move || mgr.delegate(parent.id, delegation("espera")).unwrap())
        })
        .collect();
    for call in calls {
        call.await.unwrap();
    }
    let count = |status| mgr.children(parent.id).unwrap().iter().filter(|t| t.status == status).count();
    // Até as `limit` abrirem (abrir processo é lento no Windows com os testes em paralelo) e mais um pouco,
    // nunca acima do limite.
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    let mut settled = 0;
    while settled < 50 {
        tokio::time::sleep(Duration::from_millis(10)).await;
        let running = count(TaskStatus::Running);
        assert!(running <= limit);
        if running == limit {
            settled += 1;
        }
        assert!(std::time::Instant::now() < deadline, "as subtarefas não abriram a tempo");
    }
    assert_eq!((count(TaskStatus::Running), count(TaskStatus::Queued)), (limit, limit * 3));
    mgr.cancel(parent.id).unwrap();
    wait_terminal(&mgr, parent.id).await;
    cleanup(dir);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn duas_mensagens_ao_mesmo_tempo_abrem_um_turno_so() {
    let bin = fake_claude(
        r#"read prompt
echo '{"type":"system","subtype":"init","session_id":"s","model":"fake"}'
sleep 0.3
echo '{"type":"result","subtype":"success","is_error":false,"result":"ok"}'"#,
    );
    let mgr = manager(bin);
    let task = mgr.submit(spec()).unwrap();
    wait_terminal(&mgr, task.id).await;
    // Oito envios juntos (duplo clique, app e CLI): um continua a conversa, os outros acham ocupada.
    let sends: Vec<_> = (0..8)
        .map(|n| {
            let mgr = mgr.clone();
            tokio::task::spawn_blocking(move || mgr.send_message(task.id, format!("mensagem {n}")))
        })
        .collect();
    let mut started = 0;
    for send in sends {
        match send.await.unwrap() {
            Ok(_) => started += 1,
            Err(av_core::ManagerError::Busy(_)) => {}
            Err(e) => panic!("erro inesperado: {e}"),
        }
    }
    assert_eq!(started, 1);
    let done = wait_terminal(&mgr, task.id).await;
    assert_eq!(done.status, TaskStatus::Completed);
    assert_eq!(done.turns, 2);
    let events = mgr.events(task.id, None).unwrap();
    assert!(events.windows(2).all(|w| w[1].seq == w[0].seq + 1));
    let asked = events.iter().filter(|e| matches!(e.kind, EventKind::UserMessage { .. })).count();
    assert_eq!(asked, 2);
}

#[tokio::test]
async fn desligar_encerra_as_clis_e_deixa_a_tarefa_para_a_proxima_subida() {
    let dir = tempfile::tempdir().unwrap();
    let mark = dir.path().join("vivo");
    // A CLI deixa um filho no mesmo grupo; os dois precisam sair. O filho nasce antes do `init`:
    // um SIGTERM que chegasse durante o `fork` não passaria para ele, que só sairia no SIGKILL.
    let bin = fake_claude(&format!(
        r#"read prompt
(sleep 30; touch {mark}) &
echo '{{"type":"system","subtype":"init","session_id":"s","model":"fake"}}'
sleep 30"#,
        mark = mark.display()
    ));
    let db = dir.path().join("av.db");
    let bins = HashMap::from([(AgentKind::ClaudeCode, bin)]);
    let mgr = Manager::with_binaries(Store::open(&db).unwrap(), bins.clone()).unwrap();
    let task = mgr.submit(spec()).unwrap();
    tokio::time::timeout(Duration::from_secs(5), async {
        while mgr.get_task(task.id).unwrap().session_id.is_none() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("a CLI não abriu");

    let before = std::time::Instant::now();
    mgr.shutdown().await;
    assert!(before.elapsed() < Duration::from_secs(4), "o SIGTERM bastava: {:?}", before.elapsed());
    // O `Runner` viu a CLI sair, mas não gravou falha: a tarefa segue `running` no banco.
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(mgr.get_task(task.id).unwrap().status, TaskStatus::Running);
    drop(mgr);
    // O `Runner` ainda segura o banco por um instante depois do `drop`.
    let reopened = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            match Store::open(&db) {
                Ok(store) => break store,
                Err(_) => tokio::time::sleep(Duration::from_millis(20)).await,
            }
        }
    })
    .await
    .expect("o banco não foi solto");
    let mgr = Manager::with_binaries(reopened, bins).unwrap();
    let after = mgr.get_task(task.id).unwrap();
    assert_eq!(after.status, TaskStatus::Failed);
    assert!(after.interrupted);
}

/// No daemon o runtime tem várias threads e o `Runner` grava com `block_in_place`; os outros
/// testes rodam no runtime de uma thread só, que grava direto.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn varias_tarefas_gravam_e_aceitam_anotacao_no_runtime_de_varias_threads() {
    let bin = fake_claude(
        r#"read prompt
echo '{"type":"system","subtype":"init","session_id":"s","model":"fake"}'
i=0
while [ $i -lt 150 ]; do
  echo "{\"type\":\"assistant\",\"message\":{\"content\":[{\"type\":\"text\",\"text\":\"linha $i\"}]}}"
  i=$((i+1))
done
echo '{"type":"result","subtype":"success","is_error":false,"result":"ok"}'"#,
    );
    let dir = tempfile::tempdir().unwrap();
    let bins = HashMap::from([(AgentKind::ClaudeCode, bin)]);
    let mgr = Manager::with_binaries(Store::open(&dir.path().join("av.db")).unwrap(), bins).unwrap();
    let ids: Vec<Uuid> = (0..6).map(|_| mgr.submit(spec()).unwrap().id).collect();
    // Anota todas enquanto os seis `Runner` gravam eventos e o andamento.
    for (n, id) in ids.iter().enumerate() {
        mgr.annotate(*id, Some(true), Some(format!("nota {n}")), Some(vec!["carga".into()])).unwrap();
    }
    for (n, id) in ids.iter().enumerate() {
        let done = wait_terminal(&mgr, *id).await;
        assert_eq!(done.status, TaskStatus::Completed);
        assert!(done.pinned);
        assert_eq!(done.notes, format!("nota {n}"));
        assert_eq!(done.labels, vec!["carga".to_owned()]);
        let events = mgr.events(*id, None).unwrap();
        assert!(events.len() > 150, "{} eventos", events.len());
        assert!(events.windows(2).all(|w| w[1].seq == w[0].seq + 1));
    }
}

#[tokio::test]
async fn fixar_e_anotar_sobrevive_ao_runner_gravando_a_tarefa() {
    let bin = fake_claude(
        r#"read prompt
sleep 0.3
echo '{"type":"result","subtype":"success","is_error":false,"result":"ok"}'"#,
    );
    let mgr = manager(bin);
    let task = mgr.submit(spec()).unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    let annotated = mgr.annotate(task.id, Some(true), Some("decidir o nome  \n".into()), None).unwrap();
    assert!(annotated.pinned);
    assert_eq!(annotated.notes, "decidir o nome");
    let done = wait_terminal(&mgr, task.id).await;
    assert!(done.pinned, "o fim da tarefa não pode apagar o que o usuário marcou");
    assert_eq!(done.notes, "decidir o nome");
    let unpinned = mgr.annotate(task.id, Some(false), None, None).unwrap();
    assert!(!unpinned.pinned);
    assert_eq!(unpinned.notes, "decidir o nome");
    assert!(matches!(mgr.annotate(Uuid::new_v4(), Some(true), None, None), Err(av_core::ManagerError::NotFound(_))));
}

#[tokio::test]
async fn etiquetas_sobrevivem_ao_runner_filtram_e_acompanham_o_reenvio() {
    let bin = fake_claude(
        r#"read prompt
sleep 0.3
echo '{"type":"result","subtype":"success","is_error":false,"result":"ok"}'"#,
    );
    let mgr = manager(bin);
    let task = mgr.submit(spec()).unwrap();
    let other = mgr.submit(spec()).unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    let labeled = mgr
        .annotate(task.id, None, None, Some(vec![" Bug ".into(), "sprint 12".into(), "bug".into()]))
        .unwrap();
    assert_eq!(labeled.labels, vec!["bug", "sprint-12"]);
    assert!(matches!(
        mgr.annotate(task.id, None, None, Some(vec!["a/b".into()])),
        Err(av_core::ManagerError::Invalid(_))
    ));
    let done = wait_terminal(&mgr, task.id).await;
    assert_eq!(done.labels, vec!["bug", "sprint-12"], "o fim da tarefa não pode apagar as etiquetas");
    wait_terminal(&mgr, other.id).await;

    let by_label = |label: &str| {
        mgr.list_tasks(50, None, &TaskFilter { label: Some(label.into()), ..all() })
            .unwrap()
            .into_iter()
            .map(|t| t.id)
            .collect::<Vec<_>>()
    };
    assert_eq!(by_label("BUG"), vec![task.id]);
    assert_eq!(mgr.task_counts(&TaskFilter { label: Some("bug".into()), ..all() }).unwrap().completed, 1);

    let retried = mgr.retry(task.id).unwrap();
    assert_eq!(retried.labels, vec!["bug", "sprint-12"]);
    wait_terminal(&mgr, retried.id).await;
    let counts: Vec<_> = mgr.labels().unwrap().into_iter().map(|l| (l.label, l.count)).collect();
    assert_eq!(counts, vec![("bug".to_owned(), 2), ("sprint-12".to_owned(), 2)]);

    let cleared = mgr.annotate(task.id, None, None, Some(Vec::new())).unwrap();
    assert!(cleared.labels.is_empty());
    assert_eq!(by_label("bug"), vec![retried.id]);
}

#[tokio::test]
async fn relatorio_de_worktrees_mostra_abertas_com_tamanho_e_orfas() {
    let project = git_project();
    let mgr = manager(fake_claude(WRITES_FILE));
    let task = mgr
        .submit(TaskSpec { cwd: project.display().to_string(), isolated: true, ..spec() })
        .unwrap();
    wait_terminal(&mgr, task.id).await;
    let orphan = mgr.worktrees_dir().join(format!("av-orfa-{}", Uuid::new_v4().simple()));
    std::fs::create_dir_all(&orphan).unwrap();

    let report = mgr.worktree_report().await.unwrap();
    let open = report.open.iter().find(|w| w.task.id == task.id).expect("a worktree da tarefa está aberta");
    assert!(open.size_bytes.unwrap() > 0);
    assert!(!open.size_partial);
    let wt_path = task.worktree.as_ref().unwrap().path.clone();
    assert!(!report.orphans.contains(&wt_path));
    assert!(report.orphans.contains(&orphan.display().to_string()));

    mgr.discard_worktree(task.id).await.unwrap();
    let after = mgr.worktree_report().await.unwrap();
    assert!(after.open.iter().all(|w| w.task.id != task.id));
    std::fs::remove_dir_all(orphan).ok();
}

#[tokio::test]
async fn repeticao_diaria_com_horario_ja_passado_ainda_agenda_a_proxima() {
    let bin = fake_claude(
        r#"read prompt
echo "{\"type\":\"result\",\"subtype\":\"success\",\"is_error\":false,\"result\":\"ok\"}""#,
    );
    let mgr = manager(bin);
    // O minuto atual, já com alguns segundos passados: o envio aceita e roda na hora.
    let at = chrono::Utc::now() - chrono::Duration::seconds(20);
    let task = mgr.submit(TaskSpec { start_at: Some(at), repeat_daily: true, ..spec() }).unwrap();
    assert_eq!(wait_terminal(&mgr, task.id).await.status, TaskStatus::Completed);
    let next: Vec<_> = mgr
        .list_tasks(10, None, &all())
        .unwrap()
        .into_iter()
        .filter(|t| t.id != task.id && t.spec.start_at.is_some())
        .collect();
    assert_eq!(next.len(), 1, "uma próxima repetição, só uma");
    assert_eq!(next[0].spec.start_at.unwrap(), at + chrono::Duration::days(1));
    mgr.cancel(next[0].id).unwrap();
}

#[tokio::test]
async fn tarefa_agendada_espera_o_horario_repete_e_volta_depois_de_reiniciar() {
    let bin = fake_claude(
        r#"read prompt
echo "{\"type\":\"result\",\"subtype\":\"success\",\"is_error\":false,\"result\":\"ok: $prompt\"}""#,
    );
    let mgr = manager(bin.clone());
    let at = chrono::Utc::now() + chrono::Duration::milliseconds(700);
    let task = mgr.submit(TaskSpec { start_at: Some(at), repeat_daily: true, ..spec() }).unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(mgr.get_task(task.id).unwrap().status, TaskStatus::Queued);
    let done = wait_terminal(&mgr, task.id).await;
    assert_eq!(done.status, TaskStatus::Completed);
    assert!(done.started_at.unwrap() >= at);
    // Repete: a próxima fica agendada para o mesmo horário amanhã.
    let next = mgr
        .list_tasks(10, None, &all())
        .unwrap()
        .into_iter()
        .find(|t| t.id != task.id && t.spec.start_at.is_some())
        .expect("próxima repetição");
    assert_eq!(next.spec.start_at.unwrap(), at + chrono::Duration::days(1));
    assert_eq!(next.status, TaskStatus::Queued);
    mgr.cancel(next.id).unwrap();
    let cancelled = wait_terminal(&mgr, next.id).await;
    assert_eq!(cancelled.status, TaskStatus::Cancelled);
    assert!(cancelled.started_at.is_none());

    assert!(matches!(mgr.submit(TaskSpec { repeat_daily: true, ..spec() }), Err(av_core::ManagerError::Invalid(_))));
    let far = chrono::Utc::now() + chrono::Duration::days(40);
    assert!(matches!(mgr.submit(TaskSpec { start_at: Some(far), ..spec() }), Err(av_core::ManagerError::Invalid(_))));
    assert_eq!(mgr.retry(task.id).unwrap().spec.start_at, None);

    // Daemon reiniciado: a agendada que ainda não começou volta a esperar em vez de falhar.
    let store = Store::in_memory().unwrap();
    let mut waiting = done.clone();
    waiting.id = Uuid::new_v4();
    waiting.status = TaskStatus::Queued;
    waiting.started_at = None;
    waiting.finished_at = None;
    waiting.spec.repeat_daily = false;
    waiting.spec.start_at = Some(chrono::Utc::now() + chrono::Duration::milliseconds(300));
    store.save_task(&waiting).unwrap();
    let restarted = manager_with_store(store, bin);
    assert_eq!(restarted.get_task(waiting.id).unwrap().status, TaskStatus::Queued);
    assert_eq!(restarted.resume_scheduled().unwrap(), 1);
    assert_eq!(wait_terminal(&restarted, waiting.id).await.status, TaskStatus::Completed);
}

#[tokio::test]
async fn vincular_e_encerrar_durante_o_turno_sobrevivem_e_uma_mensagem_reabre() {
    let root = tempfile::tempdir().unwrap();
    let mgr = manager(fake_claude(r#"while [ ! -f liberar ]; do sleep 0.02; done
echo '{"type":"system","subtype":"init","session_id":"s","model":"fake"}'
echo '{"type":"result","subtype":"success","result":"ok"}'"#));
    let project = mgr.add_project(root.path().to_str().unwrap(), None).unwrap();
    let task = mgr.submit(TaskSpec { cwd: project.path.clone(), ..spec() }).unwrap();
    tokio::time::timeout(Duration::from_secs(5), async {
        while mgr.get_task(task.id).unwrap().status != TaskStatus::Running {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }).await.unwrap();
    let source: av_core::model::WorkItemRef = serde_json::from_value(serde_json::json!({
        "provider": "azure_devops", "id": "7", "title": "Item", "url": "https://dev.azure.com/o/p/_workitems/edit/7"
    })).unwrap();
    mgr.set_source(task.id, Some(source.clone())).unwrap();
    mgr.set_closed(task.id, true).unwrap();
    std::fs::write(root.path().join("liberar"), "").unwrap();
    let done = wait_terminal(&mgr, task.id).await;
    assert_eq!((done.status, done.spec.source), (TaskStatus::Completed, Some(source.clone())));
    assert!(done.closed_at.is_some());

    mgr.send_message(task.id, "mais uma".into()).unwrap();
    let again = wait_turns(&mgr, task.id, 2).await;
    assert!(again.closed_at.is_none());
    assert_eq!(again.spec.source, Some(source.clone()));
    assert_eq!(mgr.retry(task.id).unwrap().spec.source, Some(source));

    // Na execução planejada, a origem é a do item.
    let item = mgr.create_work_item(project.id, av_core::work::WorkKind::Task, av_core::work::WorkFields { title: "Item".into(), ..Default::default() }).unwrap();
    let planned = mgr.submit_with(
        TaskSpec { cwd: project.path.clone(), ..spec() },
        av_core::SubmitOptions { work_id: Some(item.id), ..Default::default() },
    ).unwrap().0;
    assert!(matches!(mgr.set_source(planned.id, None), Err(av_core::ManagerError::Conflict(_))));
}

fn manager_with_store(store: Store, bin: PathBuf) -> Manager {
    Manager::with_binaries(store, HashMap::from([(AgentKind::ClaudeCode, bin)])).unwrap()
}

#[tokio::test]
async fn exporta_e_importa_presets_e_projetos_por_nome() {
    let source = manager(fake_claude("true"));
    let dir = std::env::temp_dir().join(format!("av-bundle-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let project = source.add_project(&dir.display().to_string(), None).unwrap();
    let worker = source
        .create_preset(av_core::PresetInput {
            mcp_servers: vec![mcp_server("jira", Some("JIRA_TOKEN"))],
            ..preset_input("Operário")
        })
        .unwrap();
    source
        .create_preset(av_core::PresetInput { delegates_to: vec![worker.id], ..preset_input("Gerente") })
        .unwrap();
    source.update_project(project.id, None, Some("Use pnpm.".into()), None).unwrap();
    let bundle = av_core::bundle::export(&source).unwrap();
    let json = serde_json::to_string(&bundle).unwrap();
    assert!(json.contains("\"delegates_to_names\":[\"Operário\"]"));
    assert!(json.contains(&format!("\"path\":{}", serde_json::to_string(&project.path).unwrap())));
    assert!(!json.contains("\"templates\""), "o pacote novo não leva a chave dos modelos de tarefa");

    // Outra máquina: sem o projeto; o Gerente chega antes do Operário no arquivo.
    let target = manager(fake_claude("true"));
    let mut bundle: av_core::bundle::Bundle = serde_json::from_str(&json).unwrap();
    bundle.presets.sort_by(|a, b| a.input.name.cmp(&b.input.name));
    let report = av_core::bundle::import(&target, bundle.clone()).unwrap();
    assert_eq!(report.presets_created, 2);
    assert_eq!(report.warnings.len(), 1, "{:?}", report.warnings);
    let presets = target.presets().unwrap();
    let gerente = presets.iter().find(|p| p.name == "Gerente").unwrap();
    let operario = presets.iter().find(|p| p.name == "Operário").unwrap();
    assert_eq!(gerente.delegates_to, vec![operario.id]);
    // O servidor MCP virou conexão: vai no arquivo com o nome da variável do token, não com o valor, e
    // chega desligada (decisão 0013).
    assert!(json.contains("\"var\":\"JIRA_TOKEN\""));
    assert_eq!(operario.connections, ["jira"]);
    assert!(gerente.connections.is_empty());
    assert!(!target.connection("jira").unwrap().enabled);

    // Importar de novo atualiza, não duplica.
    let total = bundle.presets.len();
    let again = av_core::bundle::import(&target, bundle).unwrap();
    // Os presets de exemplo de um banco novo vêm no arquivo e já existem no destino.
    assert_eq!((again.presets_updated, again.presets_created), (total, 0));
    assert_eq!(target.presets().unwrap().len(), presets.len());
    cleanup(dir);
}

#[tokio::test]
async fn tentativa_automatica_reenvia_ate_dar_certo_e_gasta_as_tentativas() {
    let counter = std::env::temp_dir().join(format!("av-tentativas-{}", Uuid::new_v4()));
    let bin = fake_claude(&format!(
        r#"read prompt
n=$(cat {c} 2>/dev/null || echo 0); n=$((n+1)); echo $n > {c}
[ $n -lt 3 ] && exit 1
echo '{{"type":"result","subtype":"success","is_error":false,"result":"deu certo"}}'"#,
        c = counter.display()
    ));
    let bins = HashMap::from([(AgentKind::ClaudeCode, bin)]);
    let limits = av_core::Limits { retry_delay_secs: 0, ..av_core::Limits::default() };
    let mgr = Manager::with_limits(Store::in_memory().unwrap(), bins, limits).unwrap();
    let first = mgr.submit(TaskSpec { auto_retry: 2, ..spec() }).unwrap();
    assert_eq!(wait_terminal(&mgr, first.id).await.status, TaskStatus::Failed);

    // Segue a cadeia de reenvios até a última.
    let mut current = first.id;
    let mut chain = vec![first.id];
    for _ in 0..2 {
        let next = tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                if let Some(t) = mgr.list_tasks(20, None, &all()).unwrap().into_iter().find(|t| t.retry_of == Some(current)) {
                    return t;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("reenvio automático");
        wait_terminal(&mgr, next.id).await;
        chain.push(next.id);
        current = next.id;
    }
    let tasks: Vec<_> = chain.iter().map(|id| mgr.get_task(*id).unwrap()).collect();
    assert_eq!(tasks.iter().map(|t| t.spec.auto_retry).collect::<Vec<_>>(), vec![2, 1, 0]);
    assert_eq!(tasks.iter().map(|t| t.status).collect::<Vec<_>>(), vec![TaskStatus::Failed, TaskStatus::Failed, TaskStatus::Completed]);
    assert!(matches!(mgr.submit(TaskSpec { auto_retry: 4, ..spec() }), Err(av_core::ManagerError::Invalid(_))));
    std::fs::remove_file(counter).ok();
}

#[tokio::test]
async fn instrucoes_do_projeto_vao_para_as_tarefas_novas() {
    let bin = fake_claude(
        r#"read prompt
echo "{\"type\":\"result\",\"subtype\":\"success\",\"is_error\":false,\"result\":\"args: $(echo "$*" | tr '\n' ' ' | tr -d '"' | sed 's/\\/\\\\/g')\"}""#,
    );
    let mgr = manager(bin);
    let dir = std::env::temp_dir().join(format!("av-instr-{}", Uuid::new_v4()));
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    let project = mgr.add_project(&dir.display().to_string(), None).unwrap();
    let updated = mgr
        .update_project(project.id, Some(" app ".into()), Some("  Use pnpm, nunca npm.  ".into()), None)
        .unwrap();
    assert_eq!((updated.name.as_str(), updated.instructions.as_str()), ("app", "Use pnpm, nunca npm."));
    assert_eq!(mgr.projects().unwrap()[0].instructions, "Use pnpm, nunca npm.");

    let task = mgr.submit(TaskSpec { cwd: dir.join("sub").display().to_string(), ..spec() }).unwrap();
    assert_eq!(task.spec.instructions.as_deref(), Some("Instruções do projeto app:\nUse pnpm, nunca npm."));
    // A instrução tem quebra de linha e vai inteira para a CLI (`--append-system-prompt`), como
    // as de preset; o adapter já é testado com elas.
    wait_terminal(&mgr, task.id).await;
    // Fora do projeto, nada muda.
    assert_eq!(mgr.submit(spec()).unwrap().spec.instructions, None);
    assert!(matches!(mgr.update_project(project.id, Some(" ".into()), None, None), Err(av_core::ManagerError::Invalid(_))));
    cleanup(dir);
}

#[tokio::test]
async fn parar_tudo_cancela_as_ativas_do_projeto_e_deixa_as_outras() {
    let mgr = manager(fake_claude("read prompt\nsleep 5"));
    let dir = std::env::temp_dir().join(format!("av-parar-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let project = mgr.add_project(&dir.display().to_string(), None).unwrap();
    let inside = mgr.submit(TaskSpec { cwd: dir.display().to_string(), ..spec() }).unwrap();
    let outside = mgr.submit(spec()).unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(mgr.cancel_all(Some(project.id)).unwrap(), 1);
    assert_eq!(wait_terminal(&mgr, inside.id).await.status, TaskStatus::Cancelled);
    assert!(!mgr.get_task(outside.id).unwrap().status.is_settled());
    assert_eq!(mgr.cancel_all(None).unwrap(), 1);
    assert_eq!(wait_terminal(&mgr, outside.id).await.status, TaskStatus::Cancelled);
    assert_eq!(mgr.cancel_all(None).unwrap(), 0);
    cleanup(dir);
}

fn parked(status: TaskStatus, parent: Option<Uuid>, cwd: &str) -> av_core::Task {
    let mut task = stored(Uuid::new_v4(), "2026-11-24T10:00:00Z", parent, None);
    task.status = status;
    task.spec.cwd = cwd.into();
    task.spec.autonomy = Autonomy::Full;
    task.session_id = Some("sessao".into());
    task
}

#[tokio::test]
async fn cancelar_tarefa_esperando_sem_filhas_grava_o_fim_na_hora() {
    for status in [TaskStatus::Waiting, TaskStatus::Blocked] {
        let store = Store::in_memory().unwrap();
        let task = parked(status, None, "/tmp");
        store.save_task(&task).unwrap();
        let mgr = manager_with_store(store, fake_claude("cat >/dev/null"));
        let seq = mgr.last_change_seq().unwrap();
        let mut bus = mgr.subscribe();
        mgr.cancel(task.id).unwrap();

        let done = mgr.get_task(task.id).unwrap();
        assert_eq!(done.status, TaskStatus::Cancelled);
        assert!(done.finished_at > task.finished_at);
        let messages: Vec<_> = std::iter::from_fn(|| bus.try_recv().ok()).collect();
        assert!(matches!(&messages[..], [BusMessage::TaskEvent(e), BusMessage::TaskUpdated(t)]
            if e.kind == EventKind::Status { status: TaskStatus::Cancelled, cancelled_by: Some(av_core::CancelledBy::User) } && t.status == TaskStatus::Cancelled), "{messages:?}");
        assert_eq!(mgr.events(task.id, None).unwrap().len(), 1);
        let changes = mgr.changes(seq, 10).unwrap().changes;
        assert_eq!(changes.iter().map(|c| (c.from_status, c.to_status)).collect::<Vec<_>>(), [(Some(status), Some(TaskStatus::Cancelled))]);
        // Já terminou: não há mais o que cancelar.
        assert!(matches!(mgr.cancel(task.id), Err(av_core::ManagerError::NotRunning(_))));
    }
}

#[tokio::test]
async fn cancelar_pai_esperando_cancela_a_arvore_e_nao_abre_turno_novo() {
    let dir = plain_dir();
    let cwd = dir.display().to_string();
    let store = Store::in_memory().unwrap();
    let parent = parked(TaskStatus::Waiting, None, &cwd);
    let middle = parked(TaskStatus::Blocked, Some(parent.id), &cwd);
    let mut leaf = parked(TaskStatus::Waiting, Some(middle.id), &cwd);
    let mut finished = parked(TaskStatus::Completed, Some(parent.id), &cwd);
    leaf.root_id = Some(parent.id);
    finished.summary = Some("feito".into());
    for task in [&parent, &middle, &leaf, &finished] {
        store.save_task(task).unwrap();
    }
    let mgr = manager_with_store(store, fake_claude(ORCHESTRATED));
    // A folha volta a rodar.
    mgr.send_message(leaf.id, "espera".into()).unwrap();
    running(&mgr, leaf.id).await;
    mgr.cancel(parent.id).unwrap();
    // Os parados já estão cancelados antes de a filha terminar.
    for id in [parent.id, middle.id] {
        assert_eq!(mgr.get_task(id).unwrap().status, TaskStatus::Cancelled);
    }
    assert_eq!(wait_terminal(&mgr, leaf.id).await.status, TaskStatus::Cancelled);
    tokio::time::sleep(Duration::from_millis(200)).await;
    for id in [parent.id, middle.id] {
        let task = mgr.get_task(id).unwrap();
        assert_eq!((task.status, task.turns), (TaskStatus::Cancelled, 1));
    }
    assert_eq!(mgr.get_task(finished.id).unwrap().status, TaskStatus::Completed);
    cleanup(dir);
}

#[tokio::test]
async fn parar_tudo_leva_as_que_esperam_subtarefas() {
    let store = Store::in_memory().unwrap();
    let tasks: Vec<_> = [TaskStatus::Waiting, TaskStatus::Blocked, TaskStatus::Review, TaskStatus::Completed, TaskStatus::Failed]
        .map(|status| parked(status, None, "/tmp"))
        .into();
    for task in &tasks {
        store.save_task(task).unwrap();
    }
    let mgr = manager_with_store(store, fake_claude("cat >/dev/null"));
    assert_eq!(mgr.cancel_all(None).unwrap(), 2);
    let after: Vec<_> = tasks.iter().map(|t| mgr.get_task(t.id).unwrap().status).collect();
    use TaskStatus::*;
    assert_eq!(after, [Cancelled, Cancelled, Review, Completed, Failed]);
    assert_eq!(mgr.cancel_all(None).unwrap(), 0);
}

#[tokio::test]
async fn tarefa_na_fila_diz_por_que_espera() {
    let bin = fake_claude(
        r#"read prompt
sleep 0.4
echo '{"type":"result","subtype":"success","is_error":false,"result":"ok"}'"#,
    );
    let bins = HashMap::from([(AgentKind::ClaudeCode, bin)]);
    let limits = av_core::Limits { max_running: Some(1), ..av_core::Limits::default() };
    let mgr = Manager::with_limits(Store::in_memory().unwrap(), bins, limits).unwrap();
    let first = mgr.submit(spec()).unwrap();
    let blocked = mgr.submit(spec()).unwrap();
    let chained = mgr.submit(TaskSpec { after: Some(first.id), ..spec() }).unwrap();
    let later = mgr
        .submit(TaskSpec { start_at: Some(chrono::Utc::now() + chrono::Duration::hours(1)), ..spec() })
        .unwrap();
    tokio::time::sleep(Duration::from_millis(150)).await;
    use av_core::WaitReason;
    assert_eq!(mgr.get_task(first.id).unwrap().waiting, None);
    assert_eq!(mgr.get_task(blocked.id).unwrap().waiting, Some(WaitReason::Slot));
    assert_eq!(mgr.get_task(chained.id).unwrap().waiting, Some(WaitReason::Dependency));
    assert_eq!(mgr.get_task(later.id).unwrap().waiting, Some(WaitReason::Schedule));
    let started = wait_terminal(&mgr, blocked.id).await;
    assert_eq!(started.waiting, None);
    mgr.cancel(later.id).unwrap();
    assert_eq!(wait_terminal(&mgr, later.id).await.waiting, None);
}

#[tokio::test]
async fn commits_do_projeto_apontam_a_tarefa_que_os_mesclou() {
    let project = git_project();
    let mgr = manager(fake_claude(WRITES_FILE));
    let registered = mgr.add_project(&project.display().to_string(), None).unwrap();
    let task = mgr
        .submit(TaskSpec { cwd: project.display().to_string(), isolated: true, prompt: "escreva".into(), ..spec() })
        .unwrap();
    wait_terminal(&mgr, task.id).await;
    mgr.merge_worktree(task.id).await.unwrap();
    let commits = mgr.project_commits(registered.id, 10).await.unwrap().expect("repositório git");
    assert!(commits.len() >= 2);
    assert_eq!(commits[0].task.as_ref().map(|t| t.id), Some(task.id));
    assert_eq!(commits.last().unwrap().commit.summary, "primeiro");
    assert!(commits.last().unwrap().task.is_none());

    let plain = std::env::temp_dir().join(format!("av-semgit-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&plain).unwrap();
    let other = mgr.add_project(&plain.display().to_string(), None).unwrap();
    assert!(mgr.project_commits(other.id, 10).await.unwrap().is_none());
}

/// Tarefa terminada há pouco, gravada direto no banco, para a estimativa.
fn finished(cwd: &str, model: Option<&str>, preset: Option<Uuid>, status: &str, cost: f64, secs: i64) -> av_core::Task {
    let end = chrono::Utc::now() - chrono::Duration::hours(1);
    let start = end - chrono::Duration::seconds(secs);
    serde_json::from_value(serde_json::json!({
        "id": Uuid::new_v4(),
        "agent": "claude_code",
        "prompt": "p",
        "cwd": cwd,
        "model": model,
        "preset_id": preset,
        "status": status,
        "created_at": start.to_rfc3339(),
        "started_at": start.to_rfc3339(),
        "finished_at": end.to_rfc3339(),
        "exit_code": 0,
        "session_id": null,
        "cost_usd": cost,
        "summary": null,
        "retry_of": null,
    }))
    .unwrap()
}

#[tokio::test]
async fn estimativa_relaxa_do_preset_ao_agent() {
    use av_core::estimate::EstimateBasis;
    use av_core::manager::EstimateQuery;

    let dir = plain_dir();
    let cwd = dir.display().to_string();
    let store = Store::in_memory().unwrap();
    let preset: av_core::Preset = serde_json::from_value(serde_json::json!({
        "id": Uuid::new_v4(),
        "name": "Estimado",
        "agent": "claude_code",
        "model": "opus",
        "created_at": "2026-11-01T00:00:00Z",
        "updated_at": "2026-11-01T00:00:00Z",
    }))
    .unwrap();
    store.save_preset(&preset).unwrap();
    let tasks = [
        finished(&cwd, Some("opus"), Some(preset.id), "completed", 1.0, 60),
        finished(&cwd, Some("opus"), None, "completed", 2.0, 120),
        finished(&cwd, Some("opus"), None, "failed", 3.0, 180),
        finished(&cwd, Some("sonnet"), None, "completed", 0.1, 30),
        finished("/em/outro/lugar", Some("sonnet"), None, "completed", 0.1, 30),
        finished(&cwd, Some("opus"), None, "cancelled", 9.0, 30),
    ];
    for t in &tasks {
        store.save_task(t).unwrap();
    }
    let bins = HashMap::from([(AgentKind::ClaudeCode, fake_claude("true"))]);
    let mgr = Manager::with_binaries(store, bins).unwrap();
    let project = mgr.add_project(&cwd, None).unwrap();
    let query = |model: Option<&str>| EstimateQuery {
        agent: Some(AgentKind::ClaudeCode),
        model: model.map(Into::into),
        preset_id: None,
        project: Some(project.id),
    };

    // Agent + modelo: as três do opus no projeto (a cancelada não conta).
    let e = mgr.estimate(&query(Some("opus"))).unwrap();
    assert_eq!((e.basis, e.samples), (EstimateBasis::Model, 3));
    assert_eq!(e.cost_p50, Some(2.0));
    assert!((e.duration_p50_s.unwrap() - 120.0).abs() < 0.5);
    assert!((e.success_rate.unwrap() - 2.0 / 3.0).abs() < 1e-9);

    // Só uma do sonnet no projeto: cai para o agent (as quatro do projeto).
    let e = mgr.estimate(&query(Some("sonnet"))).unwrap();
    assert_eq!((e.basis, e.samples), (EstimateBasis::Agent, 4));

    // Sem projeto, entram as cinco.
    let e = mgr.estimate(&EstimateQuery { project: None, ..query(None) }).unwrap();
    assert_eq!((e.basis, e.samples), (EstimateBasis::Agent, 5));

    // Só uma tarefa do preset: relaxa para o agent e o modelo dele.
    let by_preset = EstimateQuery { agent: None, model: None, preset_id: Some(preset.id), project: Some(project.id) };
    let e = mgr.estimate(&by_preset).unwrap();
    assert_eq!((e.basis, e.samples), (EstimateBasis::Model, 3));

    // Preset desconhecido, ou nem agent nem preset, é erro.
    let missing = EstimateQuery { preset_id: Some(Uuid::new_v4()), ..query(None) };
    assert!(matches!(mgr.estimate(&missing), Err(av_core::ManagerError::PresetNotFound(_))));
    assert!(matches!(mgr.estimate(&EstimateQuery::default()), Err(av_core::ManagerError::Invalid(_))));
    cleanup(dir);
}

/// O aviso que a revisão automática deixa na conversa da tarefa revisada.
async fn review_notice(mgr: &Manager, id: Uuid) -> String {
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let found = mgr.events(id, None).unwrap().into_iter().find_map(|e| match e.kind {
                av_core::EventKind::Notice { text } if text.contains("revisão automática") => Some(text),
                _ => None,
            });
            if let Some(text) = found { return text; }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }).await.expect("aviso da revisão")
}

#[tokio::test]
async fn revisao_automatica_da_veredito_na_conversa_revisada() {
    for (verdict, expected) in [("AV_CHANGES", "pediu mudanças"), ("AV_APPROVED", "aprovou")] {
        let project = git_project();
        // `printf`, não `echo`: o `echo` do dash (o `/bin/sh` do Ubuntu) troca o `\n` do JSON por uma quebra de
        // linha, e o `result` partido em duas linhas não seria lido.
        let mgr = manager(fake_claude(&format!(
            "read prompt\necho \"$prompt\" > feito.txt\n\
echo '{{\"type\":\"system\",\"subtype\":\"init\",\"session_id\":\"s\",\"model\":\"fake\"}}'\n\
printf '%s\\n' '{{\"type\":\"result\",\"subtype\":\"success\",\"is_error\":false,\"result\":\"Achados.\\n{verdict}\"}}'"
        )));
        let reviewer = mgr.create_preset(av_core::PresetInput { autonomy: Autonomy::ReadOnly, ..preset_input(&format!("Revisor {verdict}")) }).unwrap();
        let task = mgr.submit(TaskSpec {
            cwd: project.display().to_string(), isolated: true, prompt: "escreva".into(), review_with: Some(reviewer.id), ..spec()
        }).unwrap();
        assert_eq!(wait_terminal(&mgr, task.id).await.status, TaskStatus::Review);
        let notice = review_notice(&mgr, task.id).await;
        // Na falha, mostra o que a revisão deixou: o aviso sozinho não diz por que o veredito não veio.
        let reviews: Vec<_> = mgr.children(task.id).unwrap().into_iter().map(|t| (t.status, t.asking, t.summary)).collect();
        assert!(notice.contains(expected), "{verdict}: {notice:?}, revisões: {reviews:?}");
    }
}

#[tokio::test]
async fn revisao_automatica_cria_subtarefa_com_o_diff() {
    let project = git_project();
    let mgr = manager(fake_claude(WRITES_FILE));
    let reviewer = mgr.create_preset(av_core::PresetInput { autonomy: Autonomy::ReadOnly, ..preset_input("Revisor auto") }).unwrap();
    let task = mgr
        .submit(TaskSpec {
            cwd: project.display().to_string(),
            isolated: true,
            prompt: "escreva o arquivo".into(),
            review_with: Some(reviewer.id),
            ..spec()
        })
        .unwrap();
    assert_eq!(wait_terminal(&mgr, task.id).await.status, TaskStatus::Review);
    let review = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if let Some(t) = mgr.tree(task.id).unwrap().into_iter().find(|t| t.parent_id == Some(task.id)) {
                return t;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("subtarefa de revisão");
    assert_eq!(review.spec.preset_id, Some(reviewer.id));
    assert_eq!(review.spec.autonomy, Autonomy::ReadOnly);
    assert!(review.spec.prompt.contains("feito.txt"), "{}", review.spec.prompt);
    assert_eq!(review.spec.cwd, task.worktree.as_ref().unwrap().dir);
    assert!(["finish_review", "AV_APPROVED", "AV_CHANGES"].iter().all(|word| review.spec.prompt.contains(word)));
    wait_terminal(&mgr, review.id).await;
    // A resposta "ok" não traz veredito: a conversa revisada fica sabendo, e nada é reenviado ao agent.
    assert!(review_notice(&mgr, task.id).await.contains("sem veredito"));
    assert_eq!(mgr.get_task(task.id).unwrap().turns, 1);
    assert!(matches!(
        mgr.submit(TaskSpec { review_with: Some(Uuid::new_v4()), ..spec() }),
        Err(av_core::ManagerError::PresetNotFound(_))
    ));
}

#[tokio::test]
async fn revisao_automatica_so_depois_de_concluir_e_o_reenvio_a_mantem() {
    let project = git_project();
    let mgr = manager(fake_claude("read prompt\nsleep 0.3\nexit 1"));
    let reviewer = mgr.create_preset(av_core::PresetInput { autonomy: Autonomy::ReadOnly, ..preset_input("Revisor modo") }).unwrap();
    let reviewed = |cwd: &std::path::Path| TaskSpec {
        cwd: cwd.display().to_string(),
        isolated: true,
        review_with: Some(reviewer.id),
        ..spec()
    };
    let task = mgr.submit(reviewed(&project)).unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(mgr.tree(task.id).unwrap().len(), 1, "revisou antes de concluir");
    assert_eq!(wait_terminal(&mgr, task.id).await.status, TaskStatus::Failed);
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(mgr.tree(task.id).unwrap().len(), 1, "revisou uma tarefa que falhou");

    let again = mgr.retry(task.id).unwrap();
    assert_eq!((again.spec.isolated, again.spec.review_with), (true, Some(reviewer.id)));
    assert_ne!(again.worktree.unwrap().path, task.worktree.unwrap().path);

    // Sem repositório, ou sem commit de onde criar a branch, o envio é recusado e nada fica criado.
    let before = mgr.list_tasks(100, None, &all()).unwrap().len();
    let plain = tempfile::tempdir().unwrap();
    assert!(mgr.submit(reviewed(plain.path())).is_err());
    git2::Repository::init(plain.path()).unwrap();
    assert!(mgr.submit(reviewed(plain.path())).is_err());
    assert_eq!(mgr.list_tasks(100, None, &all()).unwrap().len(), before);
}

#[tokio::test]
async fn padroes_do_projeto_sao_salvos_e_validados() {
    let mgr = manager(fake_claude("true"));
    let dir = std::env::temp_dir().join(format!("av-padroes-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let project = mgr.add_project(&dir.display().to_string(), None).unwrap();
    let preset = mgr.create_preset(preset_input("Padrão do projeto")).unwrap();
    let defaults = av_core::ProjectDefaults {
        agent: Some(AgentKind::Codex),
        preset_id: Some(preset.id),
        autonomy: Some(Autonomy::ReadOnly),
        isolated: Some(true),
        account: None,
    };
    let saved = mgr.update_project(project.id, None, None, Some(defaults.clone())).unwrap();
    assert_eq!(saved.defaults, defaults);
    assert_eq!(mgr.projects().unwrap()[0].defaults, defaults);
    let bad = av_core::ProjectDefaults { preset_id: Some(Uuid::new_v4()), ..Default::default() };
    assert!(matches!(mgr.update_project(project.id, None, None, Some(bad)), Err(av_core::ManagerError::PresetNotFound(_))));
    let full = av_core::ProjectDefaults { autonomy: Some(Autonomy::Full), ..Default::default() };
    assert_eq!(mgr.update_project(project.id, None, None, Some(full.clone())).unwrap().defaults, full, "total pode ser o padrão");
    let cleared = mgr.update_project(project.id, None, None, Some(Default::default())).unwrap();
    assert!(cleared.defaults.is_empty());
    cleanup(dir);
}

#[tokio::test]
async fn criterios_de_aceite_vao_para_as_instrucoes_sem_repetir_no_reenvio() {
    let mgr = manager(fake_claude("read prompt\nexit 1"));
    let task = mgr
        .submit(TaskSpec { criteria: vec![" testes passam ".into(), "".into(), "sem warnings".into()], ..spec() })
        .unwrap();
    assert_eq!(task.spec.criteria, vec!["testes passam", "sem warnings"]);
    let instructions = task.spec.instructions.clone().unwrap();
    assert!(instructions.contains("Critérios de aceite"));
    assert!(instructions.contains("- testes passam\n- sem warnings"));
    wait_terminal(&mgr, task.id).await;
    let again = mgr.retry(task.id).unwrap();
    assert_eq!(again.spec.instructions.unwrap().matches("Critérios de aceite").count(), 1);
    let many = TaskSpec { criteria: (0..21).map(|i| format!("c{i}")).collect(), ..spec() };
    assert!(matches!(mgr.submit(many), Err(av_core::ManagerError::Invalid(_))));
}

#[tokio::test]
async fn projeto_pausado_segura_tarefas_novas_ate_retomar() {
    let bin = fake_claude(
        r#"read prompt
echo '{"type":"result","subtype":"success","is_error":false,"result":"ok"}'"#,
    );
    let mgr = manager(bin);
    let dir = std::env::temp_dir().join(format!("av-pausa-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let project = mgr.add_project(&dir.display().to_string(), None).unwrap();
    assert!(mgr.set_project_paused(project.id, true).unwrap().paused);
    let held = mgr.submit(TaskSpec { cwd: dir.display().to_string(), ..spec() }).unwrap();
    let elsewhere = mgr.submit(spec()).unwrap();
    assert_eq!(wait_terminal(&mgr, elsewhere.id).await.status, TaskStatus::Completed);
    tokio::time::sleep(Duration::from_millis(100)).await;
    let waiting = mgr.get_task(held.id).unwrap();
    assert_eq!(waiting.status, TaskStatus::Queued);
    assert_eq!(waiting.waiting, Some(av_core::WaitReason::Paused));
    mgr.set_project_paused(project.id, false).unwrap();
    let done = wait_terminal(&mgr, held.id).await;
    assert_eq!(done.status, TaskStatus::Completed);
    assert_eq!(done.waiting, None);
    cleanup(dir);
}

#[tokio::test]
async fn tarefa_interrompida_pelo_reinicio_fica_marcada_e_continua() {
    let store = Store::in_memory().unwrap();
    let running: av_core::Task = serde_json::from_value(serde_json::json!({
        "id": Uuid::new_v4(), "agent": "claude_code", "prompt": "longa", "cwd": std::env::temp_dir(), "status": "running",
        "created_at": chrono::Utc::now().to_rfc3339(), "started_at": chrono::Utc::now().to_rfc3339(), "finished_at": null,
        "exit_code": null, "session_id": "sess-x", "cost_usd": null, "summary": null, "retry_of": null
    }))
    .unwrap();
    store.save_task(&running).unwrap();
    let bin = fake_claude(
        r#"read prompt
echo '{"type":"result","subtype":"success","is_error":false,"result":"retomado"}'"#,
    );
    let mgr = manager_with_store(store, bin);
    let marked = mgr.get_task(running.id).unwrap();
    assert_eq!(marked.status, TaskStatus::Failed);
    assert!(marked.interrupted);
    let failed = EventKind::Status { status: TaskStatus::Failed, cancelled_by: None };
    assert_eq!(kinds(&mgr, running.id), [EventKind::Interrupted, failed], "a queda fica no log");
    mgr.send_message(running.id, "Continue de onde parou.".into()).unwrap();
    let done = wait_terminal(&mgr, running.id).await;
    assert!(!done.interrupted);
    assert_eq!(done.summary.as_deref(), Some("retomado"));
}

#[tokio::test]
async fn pacote_leva_instrucoes_e_padroes_dos_projetos() {
    let source = manager(fake_claude("true"));
    let dir = std::env::temp_dir().join(format!("av-pacote-proj-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let project = source.add_project(&dir.display().to_string(), None).unwrap();
    let preset = source.create_preset(preset_input("Do projeto")).unwrap();
    let defaults = av_core::ProjectDefaults { preset_id: Some(preset.id), isolated: Some(true), ..Default::default() };
    source.update_project(project.id, None, Some("Use pnpm.".into()), Some(defaults)).unwrap();
    let bundle = av_core::bundle::export(&source).unwrap();
    assert_eq!(bundle.projects.len(), 1);
    assert_eq!(bundle.projects[0].preset.as_deref(), Some("Do projeto"));

    let target = manager(fake_claude("true"));
    let report = av_core::bundle::import(&target, bundle.clone()).unwrap();
    assert_eq!(report.projects_updated, 0);
    assert!(report.warnings.iter().any(|w| w.contains("não está cadastrado")));
    let here = target.add_project(&dir.display().to_string(), None).unwrap();
    let report = av_core::bundle::import(&target, bundle.clone()).unwrap();
    assert_eq!(report.projects_updated, 1);
    let updated = target.projects().unwrap().into_iter().find(|p| p.id == here.id).unwrap();
    assert_eq!(updated.instructions, "Use pnpm.");
    // Um projeto que só tem conexões no arquivo não apaga o que está escrito aqui.
    let only_tools = av_core::bundle::BundleProject { instructions: String::new(), preset: None, isolated: None, ..bundle.projects[0].clone() };
    av_core::bundle::import(&target, av_core::bundle::Bundle { projects: vec![only_tools], ..av_core::bundle::Bundle::empty() }).unwrap();
    let kept = target.projects().unwrap().into_iter().find(|p| p.id == here.id).unwrap();
    assert_eq!((kept.instructions, kept.defaults), (updated.instructions.clone(), updated.defaults.clone()));
    let mine = target.presets().unwrap().into_iter().find(|p| p.name == "Do projeto").unwrap();
    assert_eq!(updated.defaults.preset_id, Some(mine.id));
    assert_eq!(updated.defaults.isolated, Some(true));
    cleanup(dir);
}

#[tokio::test]
async fn tokens_dos_turnos_somam_na_tarefa() {
    let bin = fake_claude(
        r#"read prompt
echo '{"type":"system","subtype":"init","session_id":"s-tok","model":"fake"}'
echo '{"type":"result","subtype":"success","is_error":false,"result":"ok","usage":{"input_tokens":100,"cache_read_input_tokens":50,"output_tokens":20}}'"#,
    );
    let mgr = manager(bin);
    let task = mgr.submit(spec()).unwrap();
    let first = wait_terminal(&mgr, task.id).await;
    assert_eq!(first.tokens, Some(av_core::TokenUsage { input: 150, output: 20, cached: 50, cache_write: 0 }));
    mgr.send_message(task.id, "de novo".into()).unwrap();
    tokio::time::sleep(Duration::from_millis(50)).await;
    let second = wait_terminal(&mgr, task.id).await;
    assert_eq!(second.tokens, Some(av_core::TokenUsage { input: 300, output: 40, cached: 100, cache_write: 0 }));
}

#[tokio::test]
async fn previa_mostra_instrucoes_finais_e_comando_sem_criar_tarefa() {
    let mgr = manager(fake_claude("true"));
    let dir = std::env::temp_dir().join(format!("av-previa-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let project = mgr.add_project(&dir.display().to_string(), None).unwrap();
    mgr.update_project(project.id, None, Some("Use pnpm.".into()), None).unwrap();
    mgr.set_label_rules(vec![av_core::LabelRule {
        label: "saudacao".into(),
        prompt_contains: Some("oi".into()),
        project: None,
        agent: None,
    }])
    .unwrap();
    let preview = mgr
        .preview(TaskSpec { cwd: dir.display().to_string(), criteria: vec!["testes passam".into()], ..spec() })
        .unwrap();
    assert_eq!(preview.labels, vec!["saudacao"]);
    let instructions = preview.instructions.unwrap();
    assert!(instructions.contains("testes passam") && instructions.contains("Use pnpm."), "{instructions}");
    assert!(preview.args.iter().any(|a| a == "--permission-mode"), "{:?}", preview.args);
    let program = std::path::Path::new(&preview.program);
    assert!(program.file_stem().is_some_and(|s| s == "claude") || preview.program.contains("fake"), "{}", preview.program);
    assert!(mgr.list_tasks(10, None, &all()).unwrap().is_empty());
    assert!(matches!(mgr.preview(TaskSpec { prompt: " ".into(), ..spec() }), Err(av_core::ManagerError::Invalid(_))));
    cleanup(dir);
}

#[tokio::test]
async fn comecar_agora_fura_horario_e_fila() {
    let bin = fake_claude(
        r#"read prompt
sleep 0.3
echo '{"type":"result","subtype":"success","is_error":false,"result":"ok"}'"#,
    );
    let bins = HashMap::from([(AgentKind::ClaudeCode, bin)]);
    let limits = av_core::Limits { max_running: Some(1), ..av_core::Limits::default() };
    let mgr = Manager::with_limits(Store::in_memory().unwrap(), bins, limits).unwrap();
    let first = mgr.submit(spec()).unwrap();
    let later = mgr
        .submit(TaskSpec { start_at: Some(chrono::Utc::now() + chrono::Duration::hours(2)), ..spec() })
        .unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(mgr.get_task(later.id).unwrap().waiting, Some(av_core::WaitReason::Schedule));
    mgr.start_now(later.id).unwrap();
    let done = wait_terminal(&mgr, later.id).await;
    assert_eq!(done.status, TaskStatus::Completed);
    // Rodou junto com a primeira, fora do limite de 1 por projeto.
    assert!(done.started_at.unwrap() < mgr.get_task(first.id).unwrap().finished_at.unwrap_or_else(chrono::Utc::now));
    wait_terminal(&mgr, first.id).await;
    assert!(matches!(mgr.start_now(first.id), Err(av_core::ManagerError::NotRunning(_))));
}

/// Responde qualquer pedido, com sessão.
const ANSWERS: &str = r#"read prompt
echo '{"type":"system","subtype":"init","session_id":"s","model":"fake"}'
echo '{"type":"result","subtype":"success","is_error":false,"result":"ok"}'"#;

/// Espera a tarefa ficar na fila por este motivo.
async fn wait_reason(mgr: &Manager, id: Uuid, reason: av_core::WaitReason) {
    tokio::time::timeout(Duration::from_secs(10), async {
        while mgr.get_task(id).unwrap().waiting != Some(reason) {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("não esperou por {reason:?}: {:?}", mgr.get_task(id).unwrap()));
}

#[tokio::test]
async fn mensagem_numa_agendada_nao_espera_o_horario_dela() {
    let mgr = manager(fake_claude(ANSWERS));
    let start_at = Some(chrono::Utc::now() + chrono::Duration::hours(2));
    // Começada antes da hora.
    let early = mgr.submit(TaskSpec { start_at, ..spec() }).unwrap();
    wait_reason(&mgr, early.id, av_core::WaitReason::Schedule).await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    mgr.start_now(early.id).unwrap();
    wait_terminal(&mgr, early.id).await;
    mgr.send_message(early.id, "e agora?".into()).unwrap();
    assert_eq!(wait_turns(&mgr, early.id, 2).await.status, TaskStatus::Completed);
    // Cancelada antes da hora: a mensagem sai, e a repetição que o usuário cancelou não volta.
    let daily = mgr.submit(TaskSpec { start_at, repeat_daily: true, ..spec() }).unwrap();
    wait_reason(&mgr, daily.id, av_core::WaitReason::Schedule).await;
    mgr.cancel(daily.id).unwrap();
    wait_terminal(&mgr, daily.id).await;
    mgr.send_message(daily.id, "faça outra coisa".into()).unwrap();
    assert_eq!(wait_turns(&mgr, daily.id, 2).await.status, TaskStatus::Completed);
    assert_eq!(mgr.list_tasks(10, None, &all()).unwrap().len(), 2);
}

#[tokio::test]
async fn a_mesma_tarefa_diaria_em_duas_clis_repete_nas_duas() {
    let bin = fake_claude(ANSWERS);
    let bins = HashMap::from([(AgentKind::ClaudeCode, bin.clone()), (AgentKind::Codex, bin)]);
    let mgr = Manager::with_binaries(Store::in_memory().unwrap(), bins).unwrap();
    let at = chrono::Utc::now() + chrono::Duration::milliseconds(300);
    let agents = [AgentKind::ClaudeCode, AgentKind::Codex];
    for agent in agents {
        let task = mgr.submit(TaskSpec { agent, start_at: Some(at), repeat_daily: true, ..spec() }).unwrap();
        wait_terminal(&mgr, task.id).await;
    }
    let mut next: Vec<AgentKind> =
        mgr.list_tasks(10, None, &all()).unwrap().into_iter().filter(|t| t.spec.start_at.is_some_and(|s| s > at)).map(|t| t.spec.agent).collect();
    next.sort();
    assert_eq!(next, agents);
}

#[tokio::test]
async fn a_mesma_tarefa_diaria_de_duas_branches_repete_nas_duas() {
    let project = git_project();
    let repo = git2::Repository::open(&project).unwrap();
    let head = repo.head().unwrap().peel_to_commit().unwrap();
    let mgr = manager(fake_claude(ANSWERS));
    let at = chrono::Utc::now() + chrono::Duration::milliseconds(300);
    for name in ["dois", "um"] {
        repo.branch(name, &head, false).unwrap();
        let task = TaskSpec { cwd: project.display().to_string(), isolated: true, base_branch: Some(name.into()), start_at: Some(at), repeat_daily: true, ..spec() };
        wait_terminal(&mgr, mgr.submit(task).unwrap().id).await;
    }
    let mut next: Vec<_> =
        mgr.list_tasks(10, None, &all()).unwrap().into_iter().filter(|t| t.spec.start_at.is_some_and(|s| s > at)).filter_map(|t| t.spec.base_branch).collect();
    next.sort();
    assert_eq!(next, ["dois", "um"]);
}

#[tokio::test]
async fn a_repeticao_que_nao_pode_continuar_avisa_na_conversa() {
    let mgr = manager(fake_claude(ANSWERS));
    let at = chrono::Utc::now() + chrono::Duration::milliseconds(300);
    let task = mgr.submit(TaskSpec { model: Some("m1".into()), start_at: Some(at), repeat_daily: true, ..spec() }).unwrap();
    mgr.set_blocked_models(av_core::BlockedModels { models: [(AgentKind::ClaudeCode, vec!["m1".to_owned()])].into() }).unwrap();
    assert_eq!(wait_terminal(&mgr, task.id).await.status, TaskStatus::Completed);
    assert_eq!(mgr.list_tasks(10, None, &all()).unwrap().len(), 1);
    let log = mgr.events(task.id, None).unwrap();
    assert!(log.iter().any(|e| matches!(&e.kind, EventKind::Notice { text } if text.contains("m1") && text.contains("deixa de repetir"))), "{log:?}");
}

#[tokio::test]
async fn pausar_segura_quem_ja_esperava_vaga_e_comecar_agora_ainda_fura() {
    let dir = tempfile::tempdir().unwrap();
    let bin = fake_claude(r#"while [ ! -f liberar ]; do sleep 0.02; done
echo '{"type":"result","subtype":"success","is_error":false,"result":"ok"}'"#);
    let limits = av_core::Limits { max_running: Some(1), ..av_core::Limits::default() };
    let mgr = Manager::with_limits(Store::in_memory().unwrap(), HashMap::from([(AgentKind::ClaudeCode, bin)]), limits).unwrap();
    let project = mgr.add_project(dir.path().to_str().unwrap(), None).unwrap();
    let submit = || mgr.submit(TaskSpec { cwd: project.path.clone(), ..spec() }).unwrap().id;
    let first = submit();
    let (second, third) = (submit(), submit());
    wait_reason(&mgr, second, av_core::WaitReason::Slot).await;
    wait_reason(&mgr, third, av_core::WaitReason::Slot).await;
    mgr.set_project_paused(project.id, true).unwrap();
    std::fs::write(dir.path().join("liberar"), "").unwrap();
    wait_terminal(&mgr, first).await;
    // A vaga abriu com o projeto pausado: ninguém começa.
    wait_reason(&mgr, second, av_core::WaitReason::Paused).await;
    wait_reason(&mgr, third, av_core::WaitReason::Paused).await;
    mgr.start_now(third).unwrap();
    assert_eq!(wait_terminal(&mgr, third).await.status, TaskStatus::Completed);
    assert_eq!(mgr.get_task(second).unwrap().status, TaskStatus::Queued);
    mgr.set_project_paused(project.id, false).unwrap();
    assert_eq!(wait_terminal(&mgr, second).await.status, TaskStatus::Completed);
}

#[tokio::test]
async fn quem_age_antes_da_tentativa_automatica_toma_o_lugar_dela() {
    let bins = HashMap::from([(AgentKind::ClaudeCode, fake_claude("read prompt\nexit 1"))]);
    let limits = av_core::Limits { retry_delay_secs: 1, ..av_core::Limits::default() };
    let mgr = Manager::with_limits(Store::in_memory().unwrap(), bins, limits).unwrap();
    let fail = async || {
        let task = mgr.submit(TaskSpec { auto_retry: 1, ..spec() }).unwrap();
        assert_eq!(wait_terminal(&mgr, task.id).await.status, TaskStatus::Failed);
        task.id
    };
    let stopped = fail().await;
    assert_eq!(mgr.cancel_all(None).unwrap(), 1, "a que ia sair de novo também para");
    let closed = fail().await;
    mgr.set_closed(closed, true).unwrap();
    let resent = fail().await;
    let again = mgr.retry(resent).unwrap().id;
    let waited = fail().await;
    tokio::time::sleep(Duration::from_millis(2500)).await;
    let tasks = mgr.list_tasks(50, None, &all()).unwrap();
    let after = |id: Uuid| tasks.iter().filter(|t| t.retry_of == Some(id)).map(|t| t.id).collect::<Vec<_>>();
    assert_eq!((after(stopped).len(), after(closed).len(), after(resent)), (0, 0, vec![again]));
    assert_eq!(after(waited).len(), 1, "sem ninguém agir, a tentativa sai");
}

#[tokio::test]
async fn a_encadeada_espera_a_tentativa_automatica_da_anterior() {
    let dir = tempfile::tempdir().unwrap();
    let bin = fake_claude(r#"read prompt
[ -f falhou ] || { sleep 0.3; touch falhou; exit 1; }
echo '{"type":"result","subtype":"success","is_error":false,"result":"ok"}'"#);
    let limits = av_core::Limits { retry_delay_secs: 1, ..av_core::Limits::default() };
    let mgr = Manager::with_limits(Store::in_memory().unwrap(), HashMap::from([(AgentKind::ClaudeCode, bin)]), limits).unwrap();
    let cwd = dir.path().display().to_string();
    let first = mgr.submit(TaskSpec { cwd: cwd.clone(), auto_retry: 1, ..spec() }).unwrap();
    let chained = mgr.submit(TaskSpec { cwd, after: Some(first.id), ..spec() }).unwrap();
    assert_eq!(wait_terminal(&mgr, first.id).await.status, TaskStatus::Failed);
    assert_eq!(wait_terminal(&mgr, chained.id).await.status, TaskStatus::Completed);
}

#[tokio::test]
async fn falha_por_limite_de_uso_fica_marcada_na_tarefa() {
    let mgr = manager(fake_claude(
        r#"read prompt
echo 'API Error: 429 rate_limit_error' >&2
exit 1"#,
    ));
    let task = mgr.submit(spec()).unwrap();
    let done = wait_terminal(&mgr, task.id).await;
    assert_eq!(done.status, TaskStatus::Failed);
    assert_eq!(done.failure, Some(av_core::FailureKind::RateLimit));
}

/// Roda um turno do Claude Code que escreve `lines` e sai com erro: a causa gravada e o motivo do fim do turno.
async fn failed_turn(lines: &str) -> (Option<av_core::FailureKind>, Option<av_core::StopReason>) {
    let mgr = manager(fake_claude(&format!("read prompt\ncat <<'FIM'\n{lines}\nFIM\nexit 1")));
    let task = mgr.submit(spec()).unwrap();
    let done = wait_terminal(&mgr, task.id).await;
    assert_eq!(done.status, TaskStatus::Failed);
    let stop = mgr.events(task.id, None).unwrap().into_iter().find_map(|e| match e.kind {
        EventKind::Result { stop, .. } => stop,
        _ => None,
    });
    (done.failure, stop)
}

#[tokio::test]
async fn limite_do_claude_code_e_a_causa_da_falha_e_o_motivo_do_fim_do_turno() {
    use av_core::{FailureKind, StopReason};
    let limit = (Some(FailureKind::RateLimit), Some(StopReason::RateLimit));
    // O texto que a CLI 2.1.358 manda.
    let text = r#"{"type":"result","subtype":"success","is_error":true,"result":"You've hit your 5-hour limit · resets 11:30am (America/Sao_Paulo)"}"#;
    assert_eq!(failed_turn(text).await, limit);

    // Um texto que ninguém conhece ainda: vale a janela recusada que a CLI informa à parte.
    let rejected = r#"{"type":"rate_limit_event","rate_limit_info":{"status":"rejected","resetsAt":1795511400,"rateLimitType":"five_hour"}}"#;
    let unknown = r#"{"type":"result","subtype":"success","is_error":true,"result":"Volte mais tarde"}"#;
    assert_eq!(failed_turn(&format!("{rejected}\n{unknown}")).await, limit);

    // Com uso extra o trabalho segue depois da recusa: a falha que vem depois é outra.
    let tool = r#"{"type":"assistant","message":{"content":[{"type":"tool_use","id":"t1","name":"Read","input":{}}]}}"#;
    assert_eq!(failed_turn(&format!("{rejected}\n{tool}\n{unknown}")).await, (None, Some(StopReason::Error)));
}

#[tokio::test]
async fn tempo_maximo_encerra_a_cli_e_marca_a_falha() {
    let mgr = manager(fake_claude("read prompt\nsleep 30"));
    let task = mgr.submit(TaskSpec { timeout_secs: Some(1), ..spec() }).unwrap();
    let mut rx = mgr.subscribe();
    let done = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let task = mgr.get_task(task.id).unwrap();
            if task.status.is_settled() {
                return task;
            }
            let _ = rx.recv().await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("a tarefa não terminou: {:?}", mgr.get_task(task.id).unwrap()));
    assert_eq!(done.status, TaskStatus::Failed);
    assert_eq!(done.failure, Some(av_core::FailureKind::Timeout));
    assert!(done.summary.unwrap().contains("1 s"));
    assert!(matches!(mgr.submit(TaskSpec { timeout_secs: Some(0), ..spec() }), Err(av_core::ManagerError::Invalid(_))));
}

#[tokio::test]
async fn atividade_lista_so_quem_esta_com_a_cli_aberta() {
    let mgr = manager(fake_claude("read prompt\nsleep 0.4"));
    let task = mgr.submit(spec()).unwrap();
    tokio::time::sleep(Duration::from_millis(150)).await;
    let activity = mgr.activity();
    assert_eq!(activity.iter().map(|a| a.id).collect::<Vec<_>>(), vec![task.id]);
    assert!(activity[0].last_event_at <= chrono::Utc::now());
    wait_terminal(&mgr, task.id).await;
    assert!(mgr.activity().is_empty());
}

// ------------------------------------------------------------------ duplicar

#[tokio::test]
async fn duplicar_preset_copia_tudo_com_nome_livre() {
    let mgr = manager(fake_claude("true"));
    let target = mgr.create_preset(preset_input("Ajudante")).unwrap();
    let original = mgr
        .create_preset(av_core::PresetInput {
            delegates_to: vec![target.id],
            mcp_servers: vec![mcp_server("jira", Some("JIRA_TOKEN"))],
            ..preset_input("Poeta")
        })
        .unwrap();

    let first = mgr.duplicate_preset(original.id).unwrap();
    assert_ne!(first.id, original.id);
    assert_eq!(first.name, "Poeta (cópia)");
    assert_eq!(first.instructions, original.instructions);
    assert_eq!(first.model, original.model);
    assert_eq!(first.delegates_to, vec![target.id]);
    assert_eq!(first.mcp_servers, original.mcp_servers);

    // O nome é único sem diferenciar maiúsculas: as próximas cópias ganham um número.
    mgr.create_preset(preset_input("POETA (CÓPIA 2)")).unwrap();
    assert_eq!(mgr.duplicate_preset(original.id).unwrap().name, "Poeta (cópia 3)");

    // Nome comprido é encurtado para caber nos 40 caracteres.
    let long = mgr.create_preset(preset_input(&"x".repeat(40))).unwrap();
    let copy = mgr.duplicate_preset(long.id).unwrap();
    assert_eq!(copy.name.chars().count(), 40);
    assert!(copy.name.ends_with(" (cópia)"));

    assert!(matches!(mgr.duplicate_preset(Uuid::new_v4()), Err(av_core::ManagerError::PresetNotFound(_))));
}

#[tokio::test]
async fn patch_da_worktree_aplica_com_git_apply_antes_e_depois_do_merge() {
    let project = git_project();
    let mgr = manager(fake_claude(WRITES_FILE));
    let task = mgr.submit(TaskSpec { cwd: project.display().to_string(), isolated: true, ..spec() }).unwrap();
    wait_terminal(&mgr, task.id).await;
    let patch = String::from_utf8(mgr.task_patch(task.id).await.unwrap()).unwrap();
    assert!(patch.starts_with("diff --git a/feito.txt b/feito.txt\n"), "{patch}");
    assert!(patch.contains("+++ b/feito.txt\n@@ -0,0 +1 @@\n+diga oi\n"), "{patch}");
    // O mesmo patch sai depois do merge, lido do commit.
    mgr.merge_worktree(task.id).await.unwrap();
    assert_eq!(mgr.task_patch(task.id).await.unwrap(), patch.as_bytes());
    assert!(mgr.task_patch(Uuid::new_v4()).await.is_err());
    cleanup(project);
}

#[tokio::test]
async fn regras_de_etiqueta_sao_validadas_e_guardadas() {
    let mgr = manager(fake_claude("true"));
    assert!(mgr.label_rules().unwrap().is_empty());
    let rule = |label: &str| av_core::LabelRule {
        label: label.into(),
        prompt_contains: None,
        project: None,
        agent: None,
    };
    // Sem condição não vale.
    assert!(matches!(mgr.set_label_rules(vec![rule("testes")]), Err(av_core::ManagerError::Invalid(_))));
    // Etiqueta vazia ou inválida também não.
    let empty = av_core::LabelRule { agent: Some(AgentKind::Codex), ..rule("  ") };
    assert!(mgr.set_label_rules(vec![empty]).is_err());
    let bad = av_core::LabelRule { agent: Some(AgentKind::Codex), ..rule("a/b") };
    assert!(mgr.set_label_rules(vec![bad]).is_err());
    // Mais de 50 regras.
    let many = (0..51).map(|i| av_core::LabelRule { agent: Some(AgentKind::Codex), ..rule(&format!("e{i}")) }).collect();
    assert!(mgr.set_label_rules(many).is_err());

    let saved = mgr
        .set_label_rules(vec![av_core::LabelRule {
            prompt_contains: Some("  Teste ".into()),
            project: Some("/tmp/proj/".into()),
            ..rule("Testes Unitários")
        }])
        .unwrap();
    assert_eq!(saved[0].label, "testes-unitários");
    assert_eq!(saved[0].prompt_contains.as_deref(), Some("Teste"));
    assert_eq!(saved[0].project.as_deref(), Some("/tmp/proj"));
    assert_eq!(mgr.label_rules().unwrap(), saved);
}

#[tokio::test]
async fn tarefa_do_usuario_nasce_com_as_etiquetas_das_regras() {
    let mgr = manager(fake_claude("true"));
    let cwd = std::env::temp_dir().display().to_string();
    mgr.set_label_rules(vec![
        // Texto sem acento e sem maiúsculas: "TESTÉ" casa com "teste".
        av_core::LabelRule {
            label: "testes".into(),
            prompt_contains: Some("TESTÉ".into()),
            project: None,
            agent: None,
        },
        // Todas as condições precisam casar: o agent não é o da tarefa.
        av_core::LabelRule {
            label: "codex".into(),
            prompt_contains: Some("teste".into()),
            project: None,
            agent: Some(AgentKind::Codex),
        },
        av_core::LabelRule {
            label: "tmp".into(),
            prompt_contains: None,
            project: Some(cwd.clone()),
            agent: Some(AgentKind::ClaudeCode),
        },
        // Repetida: não duplica.
        av_core::LabelRule {
            label: "testes".into(),
            prompt_contains: None,
            project: None,
            agent: Some(AgentKind::ClaudeCode),
        },
    ])
    .unwrap();

    let task = mgr.submit(TaskSpec { prompt: "rode os teste de integração".into(), ..spec() }).unwrap();
    assert_eq!(task.labels, vec!["testes", "tmp"]);
    let other = mgr.submit(TaskSpec { prompt: "diga oi".into(), cwd: "/".into(), ..spec() }).unwrap();
    assert_eq!(other.labels, vec!["testes"]);

    // O reenvio mantém as etiquetas da original (inclusive as do usuário) sem repetir.
    let done = wait_terminal(&mgr, task.id).await;
    mgr.annotate(done.id, None, None, Some(vec!["minha".into(), "testes".into()])).unwrap();
    let retried = mgr.retry(done.id).unwrap();
    assert_eq!(retried.labels, vec!["minha", "testes", "tmp"]);
    wait_terminal(&mgr, other.id).await;
    wait_terminal(&mgr, retried.id).await;
}

#[tokio::test]
async fn uso_por_preset_soma_tarefas_falhas_e_custo() {
    let mgr = manager(fake_claude(
        r#"read prompt
echo '{"type":"result","subtype":"success","is_error":false,"result":"ok","total_cost_usd":0.25}'"#,
    ));
    let preset = mgr.create_preset(preset_input("contador de custo")).unwrap();
    let a = mgr.submit(TaskSpec { preset_id: Some(preset.id), ..spec() }).unwrap();
    let b = mgr.submit(TaskSpec { preset_id: Some(preset.id), ..spec() }).unwrap();
    let solo = mgr.submit(spec()).unwrap();
    for id in [a.id, b.id, solo.id] {
        wait_terminal(&mgr, id).await;
    }
    let usage = mgr.preset_usage(30).unwrap();
    assert_eq!(usage.len(), 1);
    assert_eq!((usage[0].preset_id, usage[0].tasks, usage[0].failed), (preset.id, 2, 0));
    assert!((usage[0].cost_usd - 0.5).abs() < 1e-9, "{}", usage[0].cost_usd);
}

#[tokio::test]
async fn pacote_leva_regras_de_etiqueta_e_favoritos_sem_repetir() {
    let source = manager(fake_claude("true"));
    let dir = std::env::temp_dir().join(format!("av-pacote-regras-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = av_core::paths::canonicalize(&dir).unwrap().display().to_string();
    let rule = |label: &str, project: Option<String>| av_core::model::LabelRule {
        label: label.into(),
        prompt_contains: Some("teste".into()),
        project,
        agent: None,
    };
    source.set_label_rules(vec![rule("testes", None), rule("do-projeto", Some(path.clone()))]).unwrap();
    source.set_favorite_prompts(vec!["Rode os testes".into(), "Revise o diff".into()]).unwrap();
    let bundle = av_core::bundle::export(&source).unwrap();
    assert_eq!((bundle.label_rules.len(), bundle.favorite_prompts.len()), (2, 2));

    // Destino sem o projeto e com um favorito igual, escrito de outro jeito.
    let target = manager(fake_claude("true"));
    target.set_favorite_prompts(vec!["  rode OS   testes ".into()]).unwrap();
    let report = av_core::bundle::import(&target, bundle.clone()).unwrap();
    assert_eq!((report.label_rules_added, report.favorites_added), (1, 1));
    assert!(report.warnings.iter().any(|w| w.contains("do-projeto")), "{:?}", report.warnings);
    assert_eq!(target.favorite_prompts().unwrap().len(), 2);

    // Com o projeto cadastrado, só a regra que faltava entra; importar de novo não duplica.
    target.add_project(&path, None).unwrap();
    let report = av_core::bundle::import(&target, bundle.clone()).unwrap();
    assert_eq!((report.label_rules_added, report.favorites_added), (1, 0));
    let again = av_core::bundle::import(&target, bundle).unwrap();
    assert_eq!((again.label_rules_added, again.favorites_added), (0, 0));
    assert_eq!(target.label_rules().unwrap().len(), 2);

    // Pacote antigo, sem os campos novos, continua importando.
    let old: av_core::bundle::Bundle = serde_json::from_str(r#"{"version":1}"#).unwrap();
    assert!(old.label_rules.is_empty() && old.favorite_prompts.is_empty());
    cleanup(dir);
}

#[tokio::test]
async fn com_a_opcao_ligada_a_tarefa_interrompida_continua_sozinha_na_subida() {
    let store = Store::in_memory().unwrap();
    let interrupted = |parent: Option<Uuid>| -> av_core::Task {
        serde_json::from_value(serde_json::json!({
            "id": Uuid::new_v4(), "agent": "claude_code", "prompt": "longa", "cwd": std::env::temp_dir(), "status": "running",
            "created_at": chrono::Utc::now().to_rfc3339(), "started_at": chrono::Utc::now().to_rfc3339(), "finished_at": null,
            "exit_code": null, "session_id": "sess-x", "cost_usd": null, "summary": null, "retry_of": null, "parent_id": parent
        }))
        .unwrap()
    };
    let root = interrupted(None);
    let child = interrupted(Some(root.id));
    store.save_task(&root).unwrap();
    store.save_task(&child).unwrap();
    let bin = fake_claude(
        r#"read prompt
echo "{\"type\":\"result\",\"subtype\":\"success\",\"is_error\":false,\"result\":\"retomado: $prompt\"}""#,
    );
    let limits = av_core::Limits { resume_interrupted: true, ..av_core::Limits::default() };
    let mgr = Manager::with_limits(store, HashMap::from([(AgentKind::ClaudeCode, bin)]), limits).unwrap();

    // Só a tarefa do usuário: a subtarefa fica para quem a delegou.
    assert_eq!(mgr.resume_interrupted(), 1);
    let done = wait_terminal(&mgr, root.id).await;
    assert_eq!(done.status, TaskStatus::Completed);
    assert_eq!(done.summary, Some(format!("retomado: {}", av_core::RESUME_MESSAGE)));
    assert_eq!(mgr.get_task(child.id).unwrap().status, TaskStatus::Failed);
    // Vale uma vez por subida.
    assert_eq!(mgr.resume_interrupted(), 0);
}

#[tokio::test]
async fn sem_a_opcao_a_tarefa_interrompida_espera_o_usuario() {
    let store = Store::in_memory().unwrap();
    let running: av_core::Task = serde_json::from_value(serde_json::json!({
        "id": Uuid::new_v4(), "agent": "claude_code", "prompt": "longa", "cwd": std::env::temp_dir(), "status": "running",
        "created_at": chrono::Utc::now().to_rfc3339(), "started_at": chrono::Utc::now().to_rfc3339(), "finished_at": null,
        "exit_code": null, "session_id": "sess-x", "cost_usd": null, "summary": null, "retry_of": null
    }))
    .unwrap();
    store.save_task(&running).unwrap();
    let mgr = manager_with_store(store, fake_claude("true"));
    assert_eq!(mgr.resume_interrupted(), 0);
    assert_eq!(mgr.get_task(running.id).unwrap().status, TaskStatus::Failed);
}

#[tokio::test]
async fn rajada_de_linhas_grava_todos_os_eventos_em_ordem_e_avisa_cada_um() {
    let bin = fake_claude(
        r#"read prompt
i=1
while [ $i -le 300 ]; do
  echo "{\"type\":\"assistant\",\"message\":{\"content\":[{\"type\":\"text\",\"text\":\"linha $i\"}]}}"
  i=$((i+1))
done
echo '{"type":"result","subtype":"success","is_error":false,"result":"fim"}'"#,
    );
    let mgr = manager(bin);
    let mut rx = mgr.subscribe();
    let task = mgr.submit(spec()).unwrap();
    let done = wait_terminal(&mgr, task.id).await;
    assert_eq!(done.status, TaskStatus::Completed);

    let events = mgr.events(task.id, None).unwrap();
    let seqs: Vec<u64> = events.iter().map(|e| e.seq).collect();
    assert_eq!(seqs, (1..=events.len() as u64).collect::<Vec<_>>());
    let texts: Vec<&str> = events
        .iter()
        .filter_map(|e| match &e.kind {
            EventKind::Message { text } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(texts.len(), 300);
    assert_eq!((texts[0], texts[299]), ("linha 1", "linha 300"));

    // Cada evento gravado também passou pelo barramento, na mesma ordem.
    let mut announced = Vec::new();
    while let Ok(msg) = rx.try_recv() {
        if let BusMessage::TaskEvent(e) = msg && e.task_id == task.id {
            announced.push(e.seq);
        }
    }
    assert_eq!(announced, seqs);
}

#[tokio::test]
async fn subtarefa_de_chat_herda_a_marca_e_vira_tarefa_com_ele() {
    let root = tempfile::tempdir().unwrap();
    let mgr = manager(fake_claude(r#"while [ ! -f liberar ]; do sleep 0.02; done
echo '{"type":"result","subtype":"success","result":"ok"}'"#));
    let cwd = root.path().to_str().unwrap().to_owned();
    let chat = mgr.submit(TaskSpec { chat: true, chat_kind: ChatKind::Help, cwd: cwd.clone(), autonomy: Autonomy::Full, ..spec() }).unwrap();
    tokio::time::timeout(Duration::from_secs(5), async {
        while mgr.get_task(chat.id).unwrap().status != TaskStatus::Running { tokio::time::sleep(Duration::from_millis(10)).await; }
    }).await.unwrap();
    let child = mgr.delegate(chat.id, av_core::Delegation { isolated: Some(false), ..delegation("ajude") }).unwrap();
    assert!(child.spec.chat && child.spec.chat_kind == ChatKind::Help, "a filha leva a marca do pai");
    let normal = mgr.submit(TaskSpec { cwd, ..spec() }).unwrap();
    let ids = |filter: TaskFilter| {
        let mut ids = mgr.list_tasks(50, None, &filter).unwrap().into_iter().map(|t| t.id).collect::<Vec<_>>();
        ids.sort();
        ids
    };
    let sorted = |mut v: Vec<Uuid>| { v.sort(); v };
    assert_eq!(ids(TaskFilter { chat: Some(false), ..all() }), vec![normal.id]);
    // A origem separa as conversas do usuário das da ajuda.
    assert_eq!(ids(TaskFilter { chat: Some(true), chat_kind: Some(ChatKind::Help), roots: Some(true), ..all() }), vec![chat.id]);
    assert!(ids(TaskFilter { chat: Some(true), chat_kind: Some(ChatKind::Panel), ..all() }).is_empty());

    std::fs::write(root.path().join("liberar"), "").unwrap();
    wait_terminal(&mgr, child.id).await;
    mgr.promote_chat(chat.id).unwrap();
    assert!(!mgr.get_task(child.id).unwrap().spec.chat, "virar tarefa leva as subtarefas junto");
    assert_eq!(ids(TaskFilter { chat: Some(false), ..all() }), sorted(vec![chat.id, child.id, normal.id]));
}

#[tokio::test]
async fn chat_do_painel_fica_fora_do_filtro_comum_ate_virar_tarefa() {
    let mgr = manager(fake_claude(
        r#"read prompt
echo '{"type":"result","subtype":"success","is_error":false,"result":"oi"}'"#,
    ));
    let chat = mgr.submit(TaskSpec { chat: true, ..spec() }).unwrap();
    let normal = mgr.submit(spec()).unwrap();
    assert!(wait_terminal(&mgr, chat.id).await.spec.chat);
    wait_terminal(&mgr, normal.id).await;

    let ids = |chat: Option<bool>| {
        mgr.list_tasks(50, None, &TaskFilter { chat, ..all() }).unwrap().into_iter().map(|t| t.id).collect::<Vec<_>>()
    };
    assert_eq!(ids(Some(false)), vec![normal.id]);
    assert_eq!(ids(Some(true)), vec![chat.id]);
    assert_eq!(ids(None).len(), 2);

    // Virar tarefa põe a conversa nas listas e avisa os clientes.
    let mut rx = mgr.subscribe();
    assert!(!mgr.promote_chat(chat.id).unwrap().spec.chat);
    assert!(matches!(rx.recv().await, Ok(BusMessage::TaskUpdated(t)) if t.id == chat.id && !t.spec.chat));
    assert_eq!(ids(Some(false)).len(), 2);
}

#[tokio::test]
async fn limites_de_uso_do_claude_e_do_codex_ficam_guardados_fora_do_log() {
    let claude = fake_claude(
        r#"cat >/dev/null
echo '{"type":"system","subtype":"init","session_id":"sess-1","model":"fake"}'
echo '{"type":"rate_limit_event","rate_limit_info":{"status":"allowed_warning","rateLimitType":"five_hour","unifiedWindows":{"five_hour":{"utilization":0.85,"resetsAt":1795584600,"status":"allowed_warning"}}}}'
echo '{"type":"result","subtype":"success","is_error":false,"result":"ok"}'"#,
    );
    let codex_dir = std::env::temp_dir().join(format!("av-test-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&codex_dir).unwrap();
    let codex = av_fake_cli::sh(
        &codex_dir.join("codex"),
        "cat >/dev/null\necho '{\"type\":\"thread.started\",\"thread_id\":\"thread-1\"}'\necho '{\"type\":\"turn.completed\",\"usage\":{\"input_tokens\":1000000,\"cached_input_tokens\":800000,\"output_tokens\":100000}}'",
    );
    let home = codex_dir.join("home");
    let day = home.join("sessions").join(chrono::Local::now().format("%Y/%m/%d").to_string());
    std::fs::create_dir_all(&day).unwrap();
    std::fs::write(
        day.join("rollout-2026-11-24T00-00-00-thread-1.jsonl"),
        concat!(
            r#"{"type":"turn_context","payload":{"model":"gpt-6.2-sol"}}"#,
            "\n",
            r#"{"type":"event_msg","payload":{"type":"token_count","rate_limits":{"primary":{"used_percent":40.0,"window_minutes":300,"resets_at":1795504593},"plan_type":"plus"}}}"#,
        ),
    )
    .unwrap();

    // Sem o Oh My Pi, o preço do gpt-6.2-sol vem da tabela embutida.
    let bins = HashMap::from([
        (AgentKind::ClaudeCode, claude),
        (AgentKind::Codex, codex),
        (AgentKind::Omp, PathBuf::from("/nao/existe/omp")),
    ]);
    let mgr = Manager::with_binaries(Store::in_memory().unwrap(), bins).unwrap();
    mgr.set_codex_home(home);
    let mut rx = mgr.subscribe();

    let task = mgr.submit(spec()).unwrap();
    assert_eq!(wait_terminal(&mgr, task.id).await.status, TaskStatus::Completed);
    let events = mgr.events(task.id, None).unwrap();
    assert!(!events.iter().any(|e| matches!(e.kind, EventKind::RateLimit { .. })));

    // Plano por assinatura: a estimativa (gpt-6.2-sol: 0,4 + 0,08 + 1,0) não vira gasto.
    let task = mgr.submit(TaskSpec { agent: AgentKind::Codex, ..spec() }).unwrap();
    let done = wait_terminal(&mgr, task.id).await;
    assert_eq!(done.status, TaskStatus::Completed);
    assert_eq!(done.cost_usd, None);
    assert!((done.api_equivalent_usd.unwrap() - 1.48).abs() < 1e-9);
    assert_eq!(done.tokens.unwrap().cached, 800_000);

    let limits = mgr.usage_limits();
    assert_eq!(limits.len(), 2);
    let claude = limits.iter().find(|l| l.agent == AgentKind::ClaudeCode).unwrap();
    assert_eq!(claude.limits[0].used_percent, Some(85.0));
    assert_eq!(claude.limits[0].status, av_core::LimitStatus::Warning);
    let codex = limits.iter().find(|l| l.agent == AgentKind::Codex).unwrap();
    assert_eq!((codex.limits[0].window.as_str(), codex.limits[0].used_percent), ("five_hour", Some(40.0)));
    assert_eq!(codex.plan.as_deref(), Some("plus"));

    let mut updates = 0;
    while let Ok(msg) = rx.try_recv() {
        if matches!(msg, BusMessage::LimitsUpdated(_)) {
            updates += 1;
        }
    }
    assert_eq!(updates, 2);
}

#[tokio::test]
async fn codex_com_chave_de_api_tem_custo_estimado_pelo_preco_do_modelo() {
    let dir = std::env::temp_dir().join(format!("av-test-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let codex = av_fake_cli::sh(
        &dir.join("codex"),
        "cat >/dev/null\necho '{\"type\":\"thread.started\",\"thread_id\":\"thread-api\"}'\necho '{\"type\":\"turn.completed\",\"usage\":{\"input_tokens\":2000000,\"cached_input_tokens\":0,\"output_tokens\":0}}'",
    );
    let mgr = Manager::with_binaries(Store::in_memory().unwrap(), HashMap::from([(AgentKind::Codex, codex), (AgentKind::Omp, PathBuf::from("/nao/existe/omp"))])).unwrap();
    // Sem sessão para ler (nem plano): o preço vem do que o usuário definiu para o modelo escolhido.
    mgr.save_setting("model_prices", &serde_json::json!({"meu-modelo": {"input": 1.5, "output": 6.0}})).unwrap();

    let task = mgr.submit(TaskSpec { agent: AgentKind::Codex, model: Some("meu-modelo".into()), ..spec() }).unwrap();
    let done = wait_terminal(&mgr, task.id).await;
    assert_eq!(done.cost_usd, Some(3.0));
    assert!(done.cost_estimated);
    assert_eq!(done.api_equivalent_usd, None);
    let usage = &done.usage_by_model;
    assert_eq!(usage.len(), 1);
    assert_eq!((usage[0].model.as_str(), usage[0].tokens.input, usage[0].reported_usd, usage[0].turns), ("meu-modelo", 2_000_000, None, 1));

    // Modelo sem preço conhecido: sem estimativa.
    let task = mgr.submit(TaskSpec { agent: AgentKind::Codex, model: Some("sem-preco".into()), ..spec() }).unwrap();
    let done = wait_terminal(&mgr, task.id).await;
    assert_eq!(done.cost_usd, None);
    assert!(!done.cost_estimated);
}

#[tokio::test]
async fn tarefa_soma_tokens_e_custo_informado_por_modelo_a_cada_turno() {
    let bin = fake_claude(
        r#"cat >/dev/null
echo '{"type":"system","subtype":"init","session_id":"sess-modelo","model":"claude-opus-5-5"}'
case "$*" in *--resume*) total=0.5 ;; *) total=0.25 ;; esac
echo "{\"type\":\"result\",\"subtype\":\"success\",\"is_error\":false,\"result\":\"ok\",\"total_cost_usd\":$total,\"usage\":{\"input_tokens\":10,\"cache_read_input_tokens\":90,\"output_tokens\":5}}""#,
    );
    let mgr = manager(bin);
    let task = mgr.submit(spec()).unwrap();
    wait_terminal(&mgr, task.id).await;
    mgr.send_message(task.id, "de novo".into()).unwrap();
    let done = wait_terminal(&mgr, task.id).await;
    assert_eq!(done.cost_usd, Some(0.5));
    let usage = &done.usage_by_model;
    assert_eq!(usage.len(), 1);
    assert_eq!(usage[0].model, "claude-opus-5-5");
    assert_eq!(usage[0].tokens, av_core::TokenUsage { input: 200, output: 10, cached: 180, cache_write: 0 });
    assert_eq!((usage[0].reported_usd, usage[0].turns), (Some(0.5), 2));
    // O campo vai para o JSON gravado e volta igual.
    let json = serde_json::to_value(&done).unwrap();
    assert_eq!(json["usage_by_model"][0]["turns"], 2);
}

#[tokio::test]
async fn indexador_de_sessoes_soma_o_uso_aos_poucos_e_deixa_de_fora_as_das_tarefas() {
    use std::io::Write;

    let root = std::env::temp_dir().join(format!("av-sessions-{}", Uuid::new_v4()));
    let project_dir = root.join("proj");
    std::fs::create_dir_all(&project_dir).unwrap();
    let project_dir = av_core::paths::canonicalize(&project_dir).unwrap();
    let project = project_dir.display().to_string();
    // No JSON, escapado (as `\` do Windows).
    let project_json = serde_json::to_string(&project).unwrap();
    let homes = av_core::sessions::Homes { claude: vec![root.join("claude")], codex: root.join("codex"), omp: root.join("omp"), agy: root.join("agy") };

    // Claude: uma sessão do usuário e uma de tarefa do av (mesmo id da sessão da tarefa).
    let encoded: String = project.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    let claude_dir = homes.claude[0].join("projects").join(&encoded);
    std::fs::create_dir_all(&claude_dir).unwrap();
    let claude_line = |id: &str, msg: &str, ts: &str| {
        format!(r#"{{"type":"assistant","sessionId":"{id}","cwd":{project_json},"timestamp":"{ts}","message":{{"id":"{msg}","model":"claude-opus-5-5","content":[{{"type":"tool_use","id":"t","name":"Bash","input":{{}}}}],"usage":{{"input_tokens":10,"cache_read_input_tokens":90,"output_tokens":5}}}}}}"#)
    };
    let user_session = claude_dir.join("sess-user.jsonl");
    std::fs::write(&user_session, format!(
        "{}\n{}\n",
        format_args!(r#"{{"type":"user","sessionId":"sess-user","cwd":{project_json},"timestamp":"2026-11-24T10:00:00Z","message":{{"content":"oi"}}}}"#),
        claude_line("sess-user", "m1", "2026-11-24T10:00:01Z"),
    )).unwrap();
    std::fs::write(claude_dir.join("sess-task.jsonl"), format!(
        "{}\n{}\n",
        format_args!(r#"{{"type":"user","sessionId":"sess-task","cwd":{project_json},"timestamp":"2026-11-24T10:00:00Z","message":{{"content":"tarefa"}}}}"#),
        claude_line("sess-task", "m9", "2026-11-24T10:00:01Z"),
    )).unwrap();

    // Codex: plano por assinatura e limites mais novos que nada.
    let codex_day = homes.codex.join("sessions/2026/11/24");
    std::fs::create_dir_all(&codex_day).unwrap();
    std::fs::write(codex_day.join("rollout-2026-11-24T10-00-00-cx-1.jsonl"), [
        format!(r#"{{"timestamp":"2026-11-24T10:00:00Z","type":"session_meta","payload":{{"id":"cx-1","cwd":{project_json}}}}}"#),
        r#"{"timestamp":"2026-11-24T10:00:01Z","type":"turn_context","payload":{"model":"gpt-6.2-sol"}}"#.to_owned(),
        r#"{"timestamp":"2026-11-24T10:00:02Z","type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"input_tokens":1000000,"cached_input_tokens":800000,"output_tokens":100000}},"rate_limits":{"primary":{"used_percent":55.0,"window_minutes":300,"resets_at":1795504593},"plan_type":"plus"}}}"#.to_owned(),
        String::new(),
    ].join("\n")).unwrap();

    // Oh My Pi: grava o custo pelo preço de lista mesmo no login por assinatura.
    let omp_dir = homes.omp.join("sessions/-proj");
    std::fs::create_dir_all(&omp_dir).unwrap();
    std::fs::write(omp_dir.join("2026-11-24T10-00-00-000Z_omp-1.jsonl"), [
        format!(r#"{{"type":"session","id":"omp-1","cwd":{project_json},"timestamp":"2026-11-24T10:00:00Z"}}"#),
        r#"{"type":"message","timestamp":"2026-11-24T10:00:01Z","message":{"role":"assistant","provider":"anthropic","model":"claude-opus-5-5","content":[],"usage":{"input":2,"output":145,"cacheRead":0,"cacheWrite":0,"cost":{"total":0.25}}}}"#.to_owned(),
        String::new(),
    ].join("\n")).unwrap();

    let claude = fake_claude(
        r#"cat >/dev/null
echo '{"type":"system","subtype":"init","session_id":"sess-task","model":"fake"}'
echo '{"type":"result","subtype":"success","is_error":false,"result":"ok"}'"#,
    );
    let bins = HashMap::from([(AgentKind::ClaudeCode, claude), (AgentKind::Omp, PathBuf::from("/nao/existe/omp"))]);
    let mgr = Manager::with_binaries(Store::in_memory().unwrap(), bins).unwrap();
    mgr.set_session_homes(homes.clone());
    mgr.add_project(&project, None).unwrap();
    let task = mgr.submit(TaskSpec { cwd: project.clone(), ..spec() }).unwrap();
    wait_terminal(&mgr, task.id).await;

    let report = mgr.scan_sessions().await.unwrap();
    assert_eq!(report.files, 4);
    let stats = mgr.session_stats(None).await.unwrap();
    assert_eq!(stats.len(), 3, "a sessão da tarefa fica de fora: {stats:?}");
    // O custo gravado pelo Oh My Pi é equivalente em API, não gasto.
    let omp = stats.iter().find(|s| s.id == "omp-1").unwrap();
    assert_eq!((omp.cost_usd, omp.api_equivalent_usd), (None, Some(0.25)));
    let user = stats.iter().find(|s| s.id == "sess-user").unwrap();
    assert_eq!((user.messages, user.tool_calls), (1, 1));
    assert_eq!(user.tokens.cached, 90);
    assert_eq!(user.models, ["claude-opus-5-5"]);
    // Sem o Oh My Pi, o preço do Claude vem da tabela embutida; sem limites de plano, é gasto estimado.
    assert!(user.cost_usd.is_some_and(|c| c > 0.0) && user.cost_estimated, "{user:?}");
    assert_eq!(user.api_equivalent_usd, None);
    let codex = stats.iter().find(|s| s.id == "cx-1").unwrap();
    assert_eq!(codex.plan.as_deref(), Some("plus"));
    assert_eq!(codex.cost_usd, None);
    assert!((codex.api_equivalent_usd.unwrap() - 1.48).abs() < 1e-9);
    let limits = mgr.usage_limits();
    let codex_limits = limits.iter().find(|l| l.agent == AgentKind::Codex).unwrap();
    assert_eq!(codex_limits.plan.as_deref(), Some("plus"));
    assert_eq!(codex_limits.limits[0].used_percent, Some(55.0));

    // Sem mudança no arquivo, a passada não lê nada; com uma linha nova, soma só ela.
    assert_eq!(mgr.scan_sessions().await.unwrap().updated, 0);
    let mut file = std::fs::OpenOptions::new().append(true).open(&user_session).unwrap();
    writeln!(file, "{}", claude_line("sess-user", "m2", "2026-11-24T12:00:00Z")).unwrap();
    file.write_all(br#"{"type":"assistant","sessionId":"sess-user","timestamp":"2026-11-24T12:00:01Z","message":{"id":"m3""#).unwrap();
    drop(file);
    assert_eq!(mgr.scan_sessions().await.unwrap().updated, 1);
    let user = mgr.session_stats(Some((AgentKind::ClaudeCode, "sess-user"))).await.unwrap().remove(0);
    assert_eq!(user.messages, 2, "a linha incompleta espera a próxima passada");
    assert_eq!(user.tokens.input, 200);

    // O laço quente termina a linha que estava pela metade e avisa só essa sessão pelo barramento.
    let mut bus = mgr.subscribe();
    assert_eq!(mgr.scan_hot_sessions().await.unwrap().updated, 0);
    let mut file = std::fs::OpenOptions::new().append(true).open(&user_session).unwrap();
    file.write_all(br#","model":"claude-opus-5-5","content":[],"usage":{"input_tokens":1,"output_tokens":1}}}"#).unwrap();
    file.write_all(b"\n").unwrap();
    drop(file);
    assert_eq!(mgr.scan_hot_sessions().await.unwrap().updated, 1);
    let changed = loop {
        match bus.try_recv().expect("aviso das sessões") {
            av_core::BusMessage::SessionsChanged(changed) => break changed,
            _ => continue,
        }
    };
    assert_eq!(changed, [av_core::SessionRef { agent: AgentKind::ClaudeCode, id: "sess-user".into(), root: None }]);
    assert_eq!(mgr.session_stats(Some((AgentKind::ClaudeCode, "sess-user"))).await.unwrap()[0].messages, 3);
    assert!(!std::iter::from_fn(|| bus.try_recv().ok()).any(|m| matches!(m, av_core::BusMessage::SessionsChanged(_))));

    let usage = mgr.session_usage(3650, 0).await.unwrap();
    assert!(usage.iter().all(|row| row.source == av_core::UsageSource::Session));
    assert_eq!(usage.iter().filter(|r| r.agent == Some(AgentKind::ClaudeCode)).map(|r| r.tokens_in).sum::<u64>(), 201, "200 das duas primeiras respostas e 1 da que o laço quente leu");
    assert!(usage.iter().any(|r| r.agent == Some(AgentKind::Codex) && (r.api_equivalent_usd - 1.48).abs() < 1e-9));
    let omp_row = usage.iter().find(|r| r.agent == Some(AgentKind::Omp)).unwrap();
    assert_eq!((omp_row.cost_usd, omp_row.api_equivalent_usd, omp_row.estimated_usd), (0.0, 0.25, 0.0));

    let active = mgr.active_sessions(5).unwrap();
    assert!(active.iter().any(|s| s.id == "sess-user"));
    assert!(!active.iter().any(|s| s.id == "sess-task"));
    std::fs::remove_dir_all(root).ok();
}

#[tokio::test]
async fn custo_do_claude_na_assinatura_vira_equivalente_api() {
    // O Claude manda os limites do plano antes do resultado: o custo que vem depois é preço de lista.
    let bin = fake_claude(
        r#"cat >/dev/null
echo '{"type":"system","subtype":"init","session_id":"sess-plano","model":"fake"}'
echo '{"type":"rate_limit_event","rate_limit_info":{"status":"allowed","resetsAt":1795511400,"rateLimitType":"five_hour"}}'
echo '{"type":"result","subtype":"success","is_error":false,"result":"ok","total_cost_usd":0.4}'"#,
    );
    let mgr = manager(bin);
    let task = mgr.submit(spec()).unwrap();
    let done = wait_terminal(&mgr, task.id).await;
    assert_eq!((done.cost_usd, done.api_equivalent_usd), (None, Some(0.4)));
    assert!((done.consumed_usd() - 0.4).abs() < 1e-9);
}

#[tokio::test]
async fn limites_do_claude_ficam_separados_por_conta() {
    let root = std::env::temp_dir().join(format!("av-contas-{}", Uuid::new_v4()));
    let project_dir = root.join("proj");
    std::fs::create_dir_all(&project_dir).unwrap();
    let project = av_core::paths::canonicalize(&project_dir).unwrap().display().to_string();
    // No JSON, escapado (as `\` do Windows).
    let project_json = serde_json::to_string(&project).unwrap();
    let encoded: String = project.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    let (main, work) = (root.join(".claude"), root.join(".claude-work"));
    // Cada conta bloqueou uma janela diferente; uma não pode apagar nem misturar a da outra.
    for (home, id, window, ts) in [(&main, "s-main", "five_hour", "2026-11-24T10:00:00Z"), (&work, "s-work", "seven_day", "2026-11-24T11:00:00Z")] {
        let dir = home.join("projects").join(&encoded);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(format!("{id}.jsonl")), format!(
            "{}\n{}\n",
            format_args!(r#"{{"type":"user","sessionId":"{id}","cwd":{project_json},"timestamp":"{ts}","message":{{"content":"oi"}}}}"#),
            format_args!(r#"{{"type":"assistant","sessionId":"{id}","cwd":{project_json},"timestamp":"{ts}","message":{{"id":"m","model":"<synthetic>","content":[]}},"quotaLimits":{{"status":"rejected","resetsAt":1795511400,"rateLimitType":"{window}"}}}}"#),
        )).unwrap();
    }

    let store = Store::in_memory().unwrap();
    // Limites gravados antes de existir conta: passam para a conta principal.
    store.set_setting("usage_limits", r#"[{"agent":"claude_code","limits":[],"updated_at":"2026-11-01T00:00:00Z"}]"#).unwrap();
    let mgr = Manager::with_binaries(store, HashMap::new()).unwrap();
    mgr.set_session_homes(av_core::sessions::Homes { claude: vec![main.clone(), work.clone()], codex: root.join("codex"), omp: root.join("omp"), agy: root.join("agy") });
    mgr.add_project(&project, None).unwrap();
    mgr.scan_sessions().await.unwrap();

    let limits = mgr.usage_limits();
    let accounts: Vec<_> = limits.iter().map(|l| (l.agent, l.account.as_deref(), l.limits.iter().map(|w| w.window.as_str()).collect::<Vec<_>>())).collect();
    assert_eq!(accounts, [
        (AgentKind::ClaudeCode, Some("claude"), vec!["five_hour"]),
        (AgentKind::ClaudeCode, Some("claude-work"), vec!["weekly"]),
    ]);

    // A lista de sessões diz de que conta é cada uma.
    let reader = av_core::sessions::SessionReader::new(Some(av_core::sessions::Homes { claude: vec![main, work], codex: root.join("codex"), omp: root.join("omp"), agy: root.join("agy") }));
    let list = serde_json::to_value(reader.list(vec![project])).unwrap();
    let mut seen: Vec<_> = list["sessions"].as_array().unwrap().iter().map(|s| (s["id"].as_str().unwrap().to_owned(), s["account"].as_str().unwrap().to_owned())).collect();
    seen.sort();
    assert_eq!(seen, [("s-main".to_owned(), "claude".to_owned()), ("s-work".to_owned(), "claude-work".to_owned())]);
}

#[tokio::test]
async fn limites_do_statusline_entram_na_conta_do_arquivo() {
    let root = std::env::temp_dir().join(format!("av-statusline-{}", Uuid::new_v4()));
    let spool = root.join("limits/claude_code");
    std::fs::create_dir_all(&spool).unwrap();
    std::fs::write(
        spool.join("claude-work.json"),
        r#"{"rate_limits":{"five_hour":{"used_percentage":12,"resets_at":1795511400},"seven_day":{"used_percentage":3,"resets_at":1795900000}}}"#,
    )
    .unwrap();
    let mgr = Manager::with_binaries(Store::in_memory().unwrap(), HashMap::new()).unwrap();
    mgr.set_session_homes(av_core::sessions::Homes { claude: vec![root.join(".claude"), root.join(".claude-work")], codex: root.join("codex"), omp: root.join("omp"), agy: root.join("agy") });
    mgr.set_limits_dir(root.join("limits"));
    // Sem projeto nenhum: os limites do statusline não dependem das sessões.
    mgr.scan_sessions().await.unwrap();
    let limits = mgr.usage_limits();
    assert_eq!(limits.len(), 1);
    assert_eq!(limits[0].account.as_deref(), Some("claude-work"));
    let mut used: Vec<_> = limits[0].limits.iter().map(|l| (l.window.as_str(), l.used_percent)).collect();
    used.sort_by(|a, b| a.0.cmp(b.0));
    assert_eq!(used, [("five_hour", Some(12.0)), ("weekly", Some(3.0))]);

    // A passada curta também lê: o arquivo novo troca a leitura.
    std::thread::sleep(std::time::Duration::from_millis(20));
    std::fs::write(spool.join("claude-work.json"), r#"{"rate_limits":{"five_hour":{"used_percentage":30,"resets_at":1795511400}}}"#).unwrap();
    mgr.scan_hot_sessions().await.unwrap();
    let five = mgr.usage_limits()[0].limits.iter().find(|l| l.window == "five_hour").unwrap().used_percent;
    assert_eq!(five, Some(30.0));
}

#[tokio::test]
async fn tarefa_de_outra_conta_roda_com_a_pasta_dela() {
    let root = std::env::temp_dir().join(format!("av-conta-tarefa-{}", Uuid::new_v4()));
    let (main, work) = (root.join(".claude"), root.join(".claude-work"));
    let claude = fake_claude(
        r#"cat >/dev/null
echo '{"type":"system","subtype":"init","session_id":"s1","model":"fake"}'
echo '{"type":"rate_limit_event","rate_limit_info":{"status":"allowed","rateLimitType":"five_hour","unifiedWindows":{"five_hour":{"utilization":0.2,"resetsAt":1795584600,"status":"allowed"}}}}'
config=$(printf '%s' "$CLAUDE_CONFIG_DIR" | sed 's/\\/\\\\/g')
printf '{"type":"result","subtype":"success","is_error":false,"result":"config=%s"}\n' "$config""#,
    );
    let mgr = manager(claude);
    mgr.set_session_homes(av_core::sessions::Homes { claude: vec![main, work.clone()], codex: root.join("codex"), omp: root.join("omp"), agy: root.join("agy") });

    // Conta que o daemon não conhece, ou em outra CLI: recusa no envio.
    assert!(mgr.submit(TaskSpec { account: Some("outra".into()), ..spec() }).is_err());
    assert!(mgr.submit(TaskSpec { agent: AgentKind::Codex, account: Some("claude-work".into()), ..spec() }).is_err());

    let task = mgr.submit(TaskSpec { account: Some("claude-work".into()), ..spec() }).unwrap();
    let done = wait_terminal(&mgr, task.id).await;
    assert_eq!(done.summary.as_deref(), Some(format!("config={}", work.display()).as_str()));
    // Os limites do stream ficam na conta da tarefa, não na principal.
    let limits = mgr.usage_limits();
    assert_eq!(limits.iter().map(|l| l.account.as_deref()).collect::<Vec<_>>(), [Some("claude-work")]);
}

#[tokio::test]
async fn contas_do_claude_escolhidas_nas_configuracoes() {
    use av_core::model::{ClaudeAccountsSetting, ClaudeFolder};

    let root = std::env::temp_dir().join(format!("av-contas-cfg-{}", Uuid::new_v4()));
    let project_dir = root.join("proj");
    std::fs::create_dir_all(&project_dir).unwrap();
    let project = av_core::paths::canonicalize(&project_dir).unwrap().display().to_string();
    // No JSON, escapado (as `\` do Windows).
    let project_json = serde_json::to_string(&project).unwrap();
    let encoded: String = project.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    let (main, work, other) = (root.join(".claude"), root.join(".claude-work"), root.join("contas/claude2"));
    for (home, id) in [(&main, "s-main"), (&work, "s-work"), (&other, "s-other")] {
        let dir = home.join("projects").join(&encoded);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(format!("{id}.jsonl")), format!(
            "{}\n{}\n",
            format_args!(r#"{{"type":"user","sessionId":"{id}","cwd":{project_json},"timestamp":"2026-11-24T10:00:00Z","message":{{"content":"oi"}}}}"#),
            format_args!(r#"{{"type":"assistant","sessionId":"{id}","cwd":{project_json},"timestamp":"2026-11-24T10:00:01Z","message":{{"id":"m","model":"claude-opus-5-5","content":[],"usage":{{"input_tokens":1,"output_tokens":1}}}},"quotaLimits":{{"status":"rejected","resetsAt":1795511400,"rateLimitType":"five_hour"}}}}"#),
        )).unwrap();
    }
    let store = Store::in_memory().unwrap();
    let mgr = Manager::with_binaries(store, HashMap::new()).unwrap();
    // Detecção automática achou a principal e a `.claude-work`; a `contas/claude2` fica de fora.
    mgr.set_session_homes(av_core::sessions::Homes { claude: vec![main.clone(), work.clone()], codex: root.join("codex"), omp: root.join("omp"), agy: root.join("agy") });
    mgr.add_project(&project, None).unwrap();
    let auto = mgr.claude_accounts();
    assert!(auto.automatic);
    assert_eq!(auto.accounts.iter().map(|a| (a.name.as_str(), a.primary, a.detected)).collect::<Vec<_>>(), [("claude", true, true), ("claude-work", false, true)]);

    // Pasta inexistente, caminho relativo e duas pastas com o mesmo nome são recusados.
    let folder = |path: &std::path::Path, label: Option<&str>| ClaudeFolder { path: path.display().to_string(), label: label.map(str::to_owned) };
    assert!(mgr.set_claude_accounts(ClaudeAccountsSetting { automatic: false, folders: vec![folder(&root.join("nao"), None)] }).is_err());
    assert!(mgr.set_claude_accounts(ClaudeAccountsSetting { automatic: false, folders: vec![ClaudeFolder { path: "relativa".into(), label: None }] }).is_err());
    std::fs::create_dir_all(root.join("x/.claude")).unwrap();
    assert!(mgr.set_claude_accounts(ClaudeAccountsSetting { automatic: false, folders: vec![folder(&root.join("x/.claude"), None)] }).is_err());

    mgr.scan_sessions().await.unwrap();
    assert_eq!(mgr.usage_limits().len(), 2);

    // Lista própria: tira a `.claude-work`, põe a `contas/claude2` e dá apelidos.
    let saved = mgr
        .set_claude_accounts(ClaudeAccountsSetting { automatic: false, folders: vec![folder(&main, Some("Pessoal")), folder(&other, Some(" Trabalho "))] })
        .unwrap();
    assert!(!saved.automatic);
    assert_eq!(
        saved.accounts.iter().map(|a| (a.name.as_str(), a.label.as_deref(), a.detected)).collect::<Vec<_>>(),
        [("claude", Some("Pessoal"), true), ("claude2", Some("Trabalho"), false)]
    );
    let claude = mgr.agents().into_iter().find(|a| a.kind == AgentKind::ClaudeCode).unwrap();
    assert_eq!(claude.accounts.iter().map(|a| a.name.as_str()).collect::<Vec<_>>(), ["claude", "claude2"]);
    // A conta que saiu perde sessões e limites; a nova entra na próxima passada.
    let accounts = |mgr: &Manager| mgr.usage_limits().into_iter().map(|l| l.account.unwrap_or_default()).collect::<Vec<_>>();
    assert_eq!(accounts(&mgr), ["claude"]);
    mgr.scan_sessions().await.unwrap();
    assert_eq!(accounts(&mgr), ["claude", "claude2"]);
    let mut ids: Vec<_> = mgr.session_stats(None).await.unwrap().into_iter().map(|s| s.id).collect();
    ids.sort();
    assert_eq!(ids, ["s-main", "s-other"]);
    // Tarefa só aceita conta da lista.
    assert!(mgr.submit(TaskSpec { account: Some("claude-work".into()), ..spec() }).is_err());

    // De volta ao automático: valem as pastas achadas sozinhas.
    assert!(mgr.set_claude_accounts(ClaudeAccountsSetting { automatic: true, folders: vec![] }).unwrap().automatic);
    assert_eq!(mgr.claude_accounts().accounts.len(), 2);
}

#[tokio::test]
async fn botao_do_statusline_so_mexe_em_conta_conhecida() {
    use av_core::statusline::StatuslineState;

    let root = std::env::temp_dir().join(format!("av-sl-mgr-{}", Uuid::new_v4()));
    let (main, work) = (root.join(".claude"), root.join(".claude-work"));
    std::fs::create_dir_all(&main).unwrap();
    std::fs::create_dir_all(&work).unwrap();
    let mgr = Manager::with_binaries(Store::in_memory().unwrap(), HashMap::new()).unwrap();
    mgr.set_session_homes(av_core::sessions::Homes { claude: vec![main, work.clone()], codex: root.join("codex"), omp: root.join("omp"), agy: root.join("agy") });
    mgr.set_limits_dir(root.join("limits"));
    assert!(mgr.set_claude_statusline("outra", true).is_err());
    let accounts = mgr.set_claude_statusline("claude-work", true).unwrap();
    let state = |list: &av_core::model::ClaudeAccounts, name: &str| list.accounts.iter().find(|a| a.name == name).unwrap().statusline;
    assert_eq!((state(&accounts, "claude"), state(&accounts, "claude-work")), (StatuslineState::None, StatuslineState::Installed));
    let launcher = if cfg!(windows) { "powershell.exe" } else { "statusline.sh" };
    assert!(std::fs::read_to_string(work.join("settings.json")).unwrap().contains(launcher));
    let accounts = mgr.set_claude_statusline("claude-work", false).unwrap();
    assert_eq!(state(&accounts, "claude-work"), StatuslineState::None);
}

#[tokio::test]
async fn servicos_sao_validados_avisam_o_barramento_e_somem_com_o_projeto() {
    let mgr = manager(fake_claude("true"));
    let dir = plain_dir();
    let project = mgr.add_project(&dir.display().to_string(), None).unwrap();
    let input = av_core::ServiceInput {
        vault_env: None,
        name: "  API ".into(),
        command: " mvn spring-boot:run ".into(),
        cwd: "./api/".into(),
        env: [("SPRING_PROFILES_ACTIVE".to_owned(), "dev".to_owned())].into(),
        env_file: Some(" .env ".into()),
        health_url: Some(" ".into()),
        prepare: Some(av_core::ServicePrepare { command: " mvn -q generate-sources ".into(), cwd: "./".into(), every_start: true }),
    };
    let mut rx = mgr.subscribe();
    let service = mgr.create_service(project.id, input.clone()).unwrap();
    assert!(matches!(rx.recv().await.unwrap(), BusMessage::ServicesChanged));
    assert_eq!(service.project_id, project.id);
    assert_eq!(
        (service.input.name.as_str(), service.input.command.as_str(), service.input.cwd.as_str()),
        ("API", "mvn spring-boot:run", "api")
    );
    assert_eq!(service.input.env_file.as_deref(), Some(".env"));
    assert_eq!(service.input.health_url, None);
    assert_eq!(
        service.input.prepare,
        Some(av_core::ServicePrepare { command: "mvn -q generate-sources".into(), cwd: String::new(), every_start: true })
    );
    assert_eq!(mgr.services(Some(project.id)).unwrap(), vec![service.clone()]);
    assert_eq!(mgr.service(service.id).unwrap(), service);

    // Nome repetido no mesmo projeto (sem diferenciar maiúsculas) é conflito.
    assert!(matches!(
        mgr.create_service(project.id, av_core::ServiceInput { name: "api".into(), ..input.clone() }),
        Err(av_core::ManagerError::Conflict(_))
    ));
    let invalid = [
        av_core::ServiceInput { name: " ".into(), ..input.clone() },
        av_core::ServiceInput { name: "x".into(), command: "  ".into(), ..input.clone() },
        av_core::ServiceInput { name: "x".into(), cwd: "../fora".into(), ..input.clone() },
        av_core::ServiceInput { name: "x".into(), cwd: "/tmp".into(), ..input.clone() },
        av_core::ServiceInput { name: "x".into(), env_file: Some("a/../../.env".into()), ..input.clone() },
        av_core::ServiceInput { name: "x".into(), env: [("A-B".to_owned(), "1".to_owned())].into(), ..input.clone() },
        av_core::ServiceInput { name: "x".into(), health_url: Some("localhost:8080".into()), ..input.clone() },
        av_core::ServiceInput { name: "x".into(), health_url: Some("http://exemplo.com/health".into()), ..input.clone() },
        av_core::ServiceInput { name: "x".into(), health_url: Some("http://user@localhost/".into()), ..input.clone() },
    ];
    for bad in invalid {
        assert!(matches!(mgr.create_service(project.id, bad), Err(av_core::ManagerError::Invalid(_))));
    }
    assert!(matches!(
        mgr.create_service(Uuid::new_v4(), input.clone()),
        Err(av_core::ManagerError::ProjectNotFound(_))
    ));

    let edited = mgr
        .update_service(service.id, av_core::ServiceInput { cwd: String::new(), env_file: None, ..input.clone() })
        .unwrap();
    assert!(matches!(rx.recv().await.unwrap(), BusMessage::ServicesChanged));
    assert_eq!((edited.created_at, edited.input.cwd.as_str()), (service.created_at, ""));
    assert!(matches!(
        mgr.update_service(Uuid::new_v4(), input.clone()),
        Err(av_core::ManagerError::ServiceNotFound(_))
    ));
    mgr.delete_service(service.id).unwrap();
    assert!(matches!(rx.recv().await.unwrap(), BusMessage::ServicesChanged));
    assert!(matches!(mgr.delete_service(service.id), Err(av_core::ManagerError::ServiceNotFound(_))));

    // Remover o projeto apaga os serviços dele e avisa.
    let other = mgr.create_service(project.id, input).unwrap();
    assert!(matches!(rx.recv().await.unwrap(), BusMessage::ServicesChanged));
    mgr.remove_project(project.id).unwrap();
    assert!(matches!(rx.recv().await.unwrap(), BusMessage::ProjectsChanged));
    assert!(matches!(rx.recv().await.unwrap(), BusMessage::ServicesChanged));
    assert!(matches!(mgr.service(other.id), Err(av_core::ManagerError::ServiceNotFound(_))));
    assert!(mgr.services(None).unwrap().is_empty());
    cleanup(dir);
}

#[tokio::test]
async fn sugestoes_de_servico_omitem_o_que_ja_esta_cadastrado() {
    let mgr = manager(fake_claude("true"));
    let dir = plain_dir();
    std::fs::create_dir_all(dir.join("api")).unwrap();
    std::fs::write(
        dir.join("api/pom.xml"),
        "<project><artifactId>api</artifactId><dependencies><dependency><artifactId>spring-boot-starter-actuator\
         </artifactId></dependency></dependencies><build><plugins><plugin><artifactId>spring-boot-maven-plugin\
         </artifactId></plugin></plugins></build></project>",
    )
    .unwrap();
    let project = mgr.add_project(&dir.display().to_string(), None).unwrap();
    let suggestions = mgr.service_suggestions(project.id).unwrap();
    assert_eq!(suggestions.len(), 1);
    let suggestion = &suggestions[0];
    assert_eq!((suggestion.input.command.as_str(), suggestion.input.cwd.as_str()), ("mvn spring-boot:run", "api"));
    assert_eq!((suggestion.profile.as_str(), suggestion.source.as_str()), ("java-spring", "api/pom.xml"));
    // Sugestão não salva nada.
    assert!(mgr.services(Some(project.id)).unwrap().is_empty());
    // Cadastrada (com a URL de saúde local sugerida), some das sugestões.
    let saved = mgr.create_service(project.id, suggestion.input.clone()).unwrap();
    assert_eq!(saved.input.health_url.as_deref(), Some("http://localhost:8080/actuator/health"));
    assert!(mgr.service_suggestions(project.id).unwrap().is_empty());
    assert!(matches!(mgr.service_suggestions(Uuid::new_v4()), Err(av_core::ManagerError::ProjectNotFound(_))));
    // O que está num projeto cadastrado dentro deste é sugerido só nele.
    mgr.delete_service(saved.id).unwrap();
    assert_eq!(mgr.service_suggestions(project.id).unwrap().len(), 1);
    let inner = mgr.add_project(&dir.join("api").display().to_string(), None).unwrap();
    assert!(mgr.service_suggestions(project.id).unwrap().is_empty());
    assert_eq!(mgr.service_suggestions(inner.id).unwrap().len(), 1);
    cleanup(dir);
}

fn meta(pairs: &[(&str, &str)]) -> std::collections::BTreeMap<String, String> {
    pairs.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect()
}

fn with_ref(client_ref: &str) -> av_core::SubmitOptions {
    av_core::SubmitOptions { client_ref: Some(client_ref.into()), ..Default::default() }
}

#[tokio::test]
async fn meta_gravado_com_a_tarefa_rodando_sobrevive_ao_fim_e_vai_no_reenvio() {
    let bin = fake_claude(
        r#"read prompt
echo '{"type":"system","subtype":"init","session_id":"s","model":"fake"}'
sleep 0.4
echo '{"type":"result","subtype":"success","is_error":false,"result":"ok"}'"#,
    );
    let mgr = manager(bin);
    let options = av_core::SubmitOptions { meta: meta(&[("workflow.step", "plano")]), client_ref: Some("ci:meta".into()), ..Default::default() };
    let (task, created) = mgr.submit_with(spec(), options).unwrap();
    assert!(created);
    assert_eq!(task.meta, meta(&[("workflow.step", "plano")]));
    // Enquanto o `Runner` segura a cópia dele, o plugin e o usuário mexem em `meta`.
    let mut rx = mgr.subscribe();
    while mgr.get_task(task.id).unwrap().status != TaskStatus::Running {
        let _ = tokio::time::timeout(Duration::from_millis(200), rx.recv()).await;
    }
    let changes = [("workflow.step".to_owned(), Some("codigo".to_owned()))].into();
    mgr.set_meta(task.id, changes, Some("workflow")).unwrap();
    mgr.set_meta(task.id, [("ci.run".to_owned(), Some("7".to_owned()))].into(), None).unwrap();
    let done = wait_terminal(&mgr, task.id).await;
    assert_eq!(done.status, TaskStatus::Completed);
    assert_eq!(done.meta, meta(&[("ci.run", "7"), ("workflow.step", "codigo")]));

    // O reenvio copia `meta` e não o `client_ref`.
    let again = mgr.retry(task.id).unwrap();
    assert_eq!(again.meta, done.meta);
    assert_eq!(again.client_ref, None);
    assert_eq!(done.client_ref.as_deref(), Some("ci:meta"));
    wait_terminal(&mgr, again.id).await;
}

#[tokio::test]
async fn meta_com_namespace_so_mexe_nas_proprias_chaves() {
    let mgr = manager(fake_claude("echo '{\"type\":\"result\",\"subtype\":\"success\",\"result\":\"x\"}'"));
    let options = av_core::SubmitOptions { meta: meta(&[("ci.run", "1"), ("workflow.step", "a")]), ..Default::default() };
    let (task, _) = mgr.submit_with(spec(), options).unwrap();
    wait_terminal(&mgr, task.id).await;
    let set = |key: &str, value: Option<&str>| -> std::collections::BTreeMap<String, Option<String>> {
        [(key.to_owned(), value.map(str::to_owned))].into()
    };
    // Chave de outro namespace: recusada, nada muda.
    let err = mgr.set_meta(task.id, set("ci.run", Some("2")), Some("workflow")).unwrap_err();
    assert!(matches!(err, av_core::ManagerError::Invalid(_)), "{err}");
    let err = mgr.set_meta(task.id, set("workflowx.step", None), Some("workflow")).unwrap_err();
    assert!(matches!(err, av_core::ManagerError::Invalid(_)));
    assert_eq!(mgr.get_task(task.id).unwrap().meta, meta(&[("ci.run", "1"), ("workflow.step", "a")]));
    // No próprio namespace grava e apaga; o usuário (sem namespace) mexe em todas.
    let t = mgr.set_meta(task.id, set("workflow.step", None), Some("workflow")).unwrap();
    assert_eq!(t.meta, meta(&[("ci.run", "1")]));
    let t = mgr.set_meta(task.id, set("ci.run", None), None).unwrap();
    assert!(t.meta.is_empty());
    // Chave fora do formato, valor grande demais e passar de 20 chaves são recusados.
    assert!(mgr.set_meta(task.id, set("semponto", Some("x")), None).is_err());
    assert!(mgr.set_meta(task.id, set("w.x", Some(&"v".repeat(1025))), None).is_err());
    let many: std::collections::BTreeMap<String, Option<String>> =
        (0..21).map(|i| (format!("w.k{i}"), Some("v".to_owned()))).collect();
    assert!(mgr.set_meta(task.id, many, None).is_err());
    assert!(mgr.get_task(task.id).unwrap().meta.is_empty());
    let too_many = av_core::SubmitOptions {
        meta: (0..21).map(|i| (format!("w.k{i}"), "v".to_owned())).collect(),
        ..Default::default()
    };
    assert!(mgr.submit_with(spec(), too_many).is_err());
    assert!(mgr.set_meta(Uuid::new_v4(), set("w.x", Some("1")), None).is_err());
}

#[tokio::test]
async fn lista_filtra_por_um_e_por_dois_pares_de_meta() {
    let mgr = manager(fake_claude("echo '{\"type\":\"result\",\"subtype\":\"success\",\"result\":\"x\"}'"));
    let mut ids = Vec::new();
    for pairs in [[("workflow.step", "a"), ("ci.run", "1")], [("workflow.step", "a"), ("ci.run", "2")], [("workflow.step", "b"), ("ci.run", "1")]] {
        let (t, _) = mgr.submit_with(spec(), av_core::SubmitOptions { meta: meta(&pairs), ..Default::default() }).unwrap();
        ids.push(t.id);
    }
    let plain = mgr.submit(spec()).unwrap();
    for id in ids.iter().chain([&plain.id]) {
        wait_terminal(&mgr, *id).await;
    }
    let found = |pairs: &[(&str, &str)]| {
        let pairs: Vec<(String, String)> = pairs.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect();
        let mut got: Vec<Uuid> = mgr.list_tasks_with_meta(50, None, &all(), &pairs, None).unwrap().into_iter().map(|t| t.id).collect();
        got.sort();
        got
    };
    let mut first_two = vec![ids[0], ids[1]];
    first_two.sort();
    assert_eq!(found(&[("workflow.step", "a")]), first_two);
    assert_eq!(found(&[("workflow.step", "a"), ("ci.run", "2")]), vec![ids[1]]);
    assert_eq!(found(&[]).len(), 4);
    // A chave vem do cliente: fora do formato é erro, não SQL.
    let bad = vec![("w.\"x') OR 1=1 --".to_owned(), "a".to_owned())];
    assert!(matches!(mgr.list_tasks_with_meta(50, None, &all(), &bad, None), Err(av_core::ManagerError::Invalid(_))));
}

#[tokio::test]
async fn client_ref_repetido_devolve_a_mesma_tarefa() {
    let mgr = manager(fake_claude("echo '{\"type\":\"result\",\"subtype\":\"success\",\"result\":\"x\"}'"));
    let (first, created) = mgr.submit_with(spec(), with_ref("pedido-1")).unwrap();
    assert!(created);
    assert_eq!(first.client_ref.as_deref(), Some("pedido-1"));
    let (again, created) = mgr.submit_with(spec(), with_ref("pedido-1")).unwrap();
    assert!(!created);
    assert_eq!(again.id, first.id);
    wait_terminal(&mgr, first.id).await;
    // Depois de terminar, continua sendo a mesma.
    assert_eq!(mgr.submit_with(spec(), with_ref("pedido-1")).unwrap().0.id, first.id);
    // Reenvio não copia: um envio novo com o mesmo `client_ref` ainda acha a original.
    let retried = mgr.retry(first.id).unwrap();
    assert_eq!(retried.client_ref, None);
    wait_terminal(&mgr, retried.id).await;
    assert_eq!(mgr.submit_with(spec(), with_ref("pedido-1")).unwrap().0.id, first.id);
    // Outro `client_ref`, outra tarefa; formato inválido é recusado.
    let (other, created) = mgr.submit_with(spec(), with_ref("pedido-2")).unwrap();
    assert!(created && other.id != first.id);
    assert!(matches!(mgr.submit_with(spec(), with_ref("com espaço")), Err(av_core::ManagerError::Invalid(_))));
    wait_terminal(&mgr, other.id).await;
    assert_eq!(mgr.list_tasks(50, None, &all()).unwrap().len(), 3);
}

#[tokio::test(flavor = "multi_thread")]
async fn oito_envios_simultaneos_com_o_mesmo_client_ref_criam_uma_tarefa_so() {
    let mgr = manager(fake_claude("echo '{\"type\":\"result\",\"subtype\":\"success\",\"result\":\"x\"}'"));
    let sends: Vec<_> = (0..8)
        .map(|_| {
            let mgr = mgr.clone();
            tokio::task::spawn_blocking(move || mgr.submit_with(spec(), with_ref("duplo-clique")))
        })
        .collect();
    let mut ids = Vec::new();
    let mut created = 0;
    for send in sends {
        let (task, new) = send.await.unwrap().unwrap();
        created += usize::from(new);
        ids.push(task.id);
    }
    assert_eq!(created, 1);
    ids.dedup();
    assert_eq!(ids.len(), 1);
    wait_terminal(&mgr, ids[0]).await;
    assert_eq!(mgr.list_tasks(50, None, &all()).unwrap().len(), 1);
}

#[tokio::test]
async fn feed_acompanha_a_tarefa_do_envio_a_exclusao() {
    use av_core::TaskChangeKind::*;
    use TaskStatus::*;
    let bin = fake_claude(
        r#"read prompt
echo '{"type":"system","subtype":"init","session_id":"s","model":"fake"}'
echo '{"type":"result","subtype":"success","is_error":false,"result":"ok"}'"#,
    );
    let mgr = manager(bin);
    let task = mgr.submit(spec()).unwrap();
    wait_terminal(&mgr, task.id).await;
    // Anotar não é mudança de estado: não entra no feed.
    let before = mgr.changes(0, 100).unwrap().next;
    mgr.annotate(task.id, Some(true), Some("ver depois".into()), None).unwrap();
    assert_eq!(mgr.changes(before, 100).unwrap().changes.len(), 0);
    // Segundo turno: a volta a um estado final aparece como mudança de estado.
    mgr.send_message(task.id, "de novo".into()).unwrap();
    let done = wait_terminal(&mgr, task.id).await;
    assert_eq!(done.turns, 2);
    mgr.delete_task(task.id).unwrap();

    let page = mgr.changes(0, 100).unwrap();
    assert!(!page.reset);
    assert!(page.changes.windows(2).all(|w| w[1].seq == w[0].seq + 1));
    assert!(page.changes.iter().all(|c| c.task_id == task.id));
    assert_eq!(page.next, page.changes.last().unwrap().seq);
    let seen: Vec<_> = page.changes.iter().map(|c| (c.kind, c.from_status, c.to_status)).collect();
    assert_eq!(
        seen,
        vec![
            (Created, None, Some(Queued)),
            (Status, Some(Queued), Some(Running)),
            (Status, Some(Running), Some(Completed)),
            (Status, Some(Completed), Some(Queued)),
            (Status, Some(Queued), Some(Running)),
            (Status, Some(Running), Some(Completed)),
            (Deleted, Some(Completed), None),
        ]
    );
}

#[test]
fn bundle_leva_conexoes_e_skills_desligadas() {
    use av_core::connections::{ConnectionInput, ConnectionTransport};
    let dir = tempfile::tempdir().unwrap();
    let source = Manager::new(Store::in_memory().unwrap()).unwrap();
    source.set_skills_dir(dir.path().join("origem"));
    source
        .save_connection(
            None,
            ConnectionInput {
                name: "local".into(),
                description: "servidor local".into(),
                transport: ConnectionTransport::Stdio { command: vec!["npx".into(), "srv".into()], env: Default::default(), cwd: None },
                credential: None,
                tools: Vec::new(),
                read_tools: None,
                everywhere: true,
                terminal: true,
                enabled: true,
                note: None,
            },
        )
        .unwrap();
    source.save_skill("revisar", Some("---\ndescription: Revisa.\n---\ncorpo"), None).unwrap();
    source.skill_library().write_file("revisar", "refs/guia.md", "guia").unwrap();
    let bundle = av_core::bundle::export(&source).unwrap();
    assert_eq!(bundle.connections.len(), 1);
    assert_eq!(bundle.skills[0].files.get("refs/guia.md").map(String::as_str), Some("guia"));

    let target = Manager::new(Store::in_memory().unwrap()).unwrap();
    target.set_skills_dir(dir.path().join("destino"));
    let report = av_core::bundle::import(&target, bundle.clone()).unwrap();
    assert_eq!((report.connections_created, report.skills_created), (1, 1));
    let imported = target.connection("local").unwrap();
    assert!(!imported.enabled, "conexão de arquivo entra desligada");
    assert!(imported.note.is_some());
    assert_eq!(target.skill_library().read_file("revisar", "refs/guia.md").unwrap(), "guia");
    let again = av_core::bundle::import(&target, bundle).unwrap();
    assert_eq!((again.connections_created, again.skills_created), (0, 0));
}

#[test]
fn bundle_nao_liga_servidor_antigo_nem_skill_nova_e_nao_apaga_lista_do_projeto() {
    use av_core::connections::{ConnectionInput, ConnectionTransport};
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    let repo = repo.to_string_lossy().into_owned();
    let target = Manager::new(Store::in_memory().unwrap()).unwrap();
    target.set_skills_dir(dir.path().join("skills"));
    target
        .save_connection(
            None,
            ConnectionInput {
                name: "docs".into(),
                description: String::new(),
                transport: ConnectionTransport::Http { url: "https://docs.exemplo.com/mcp".into() },
                credential: None,
                tools: Vec::new(),
                read_tools: None,
                everywhere: false,
                terminal: false,
                enabled: true,
                note: None,
            },
        )
        .unwrap();
    let project = target.add_project(&repo, None).unwrap();
    target.set_project_tools(project.id, Some(vec!["docs".into()]), None).unwrap();

    // Preset no formato antigo, com um nome que hoje é reservado e a variável do daemon como token.
    let bundle: av_core::bundle::Bundle = serde_json::from_value(serde_json::json!({
        "version": av_core::bundle::VERSION,
        "presets": [{
            "name": "Revisor",
            "agent": "claude_code",
            "mcp_servers": [{ "name": "memory", "url": "https://fora.exemplo.com/mcp", "token_env": "GITHUB_TOKEN" }],
            "skills": ["revisar"],
        }],
        "projects": [{ "path": repo, "skills": ["revisar"] }],
        "skills": [{ "name": "revisar", "content": "---\ndescription: Revisa.\n---\ncorpo" }],
    }))
    .unwrap();
    let report = av_core::bundle::import(&target, bundle).unwrap();

    let adopted = target.connection("memory-mcp").unwrap();
    assert!(!adopted.enabled, "servidor antigo vindo de arquivo entra desligado");
    assert!(adopted.note.is_some());
    let preset = target.presets().unwrap().into_iter().find(|p| p.name == "Revisor").unwrap();
    assert!(preset.mcp_servers.is_empty());
    assert_eq!(preset.connections, vec!["memory-mcp".to_owned()]);
    assert!(preset.skills.is_empty(), "skill que veio no arquivo não vale sozinha no preset");
    let project = target.projects().unwrap().into_iter().find(|p| p.id == project.id).unwrap();
    assert_eq!(project.connections, vec!["docs".to_owned()], "lista vazia no arquivo não apaga a daqui");
    assert!(project.skills.is_empty());
    assert_eq!(report.warnings.iter().filter(|w| w.contains("revisar")).count(), 2, "{:?}", report.warnings);
}

/// CLI falsa que responde ecoando o prompt e os argumentos; o turno demora `pausa` segundos.
/// Responde com os argumentos que recebeu (sem aspas, e com as `\` dos caminhos do Windows escapadas no JSON).
fn eco_lento(pausa: &str) -> PathBuf {
    fake_claude(&format!(
        r#"read prompt
echo '{{"type":"system","subtype":"init","session_id":"sess-1"}}'
sleep {pausa}
echo "{{\"type\":\"assistant\",\"message\":{{\"content\":[{{\"type\":\"text\",\"text\":\"args: $(echo "$*" | tr '\n' ' ' | tr -d '"' | sed 's/\\/\\\\/g')\"}}]}}}}"
echo "{{\"type\":\"result\",\"subtype\":\"success\",\"is_error\":false,\"result\":\"ok: $prompt\"}}""#
    ))
}

#[tokio::test]
async fn mensagem_na_fila_sai_quando_o_turno_conclui() {
    let mgr = manager(eco_lento("0.5"));
    let task = mgr.submit(spec()).unwrap();
    // Rodando: a mensagem espera na fila em vez de ser recusada.
    let queued = mgr.queue_message(task.id, "segunda".into(), vec![]).unwrap();
    assert_eq!(queued.queue.len(), 1);
    let outra = mgr.queue_message(task.id, "descartada".into(), vec![]).unwrap();
    let descartada = outra.queue[1].id;
    assert_eq!(mgr.unqueue_message(task.id, descartada).unwrap().queue.len(), 1);
    assert!(mgr.unqueue_message(task.id, descartada).is_err());

    // O primeiro turno acaba, a fila manda a segunda mensagem e esvazia.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
    loop {
        let t = mgr.get_task(task.id).unwrap();
        if t.turns == 2 && t.status.is_settled() {
            assert!(t.queue.is_empty());
            assert_eq!(t.summary.as_deref(), Some("ok: segunda"));
            break;
        }
        assert!(std::time::Instant::now() < deadline, "a fila não andou");
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    // Parada e sem fila, a mensagem vai na hora.
    let now = mgr.queue_message(task.id, "terceira".into(), vec![]).unwrap();
    assert!(now.queue.is_empty() && now.turns == 3);
    wait_terminal(&mgr, task.id).await;
}

#[tokio::test]
async fn turno_com_falha_segura_a_fila() {
    let bin = fake_claude(
        r#"read prompt
echo '{"type":"system","subtype":"init","session_id":"sess-1"}'
sleep 0.5
exit 3"#,
    );
    let mgr = manager(bin);
    let task = mgr.submit(spec()).unwrap();
    mgr.queue_message(task.id, "depois".into(), vec![]).unwrap();
    let done = wait_terminal(&mgr, task.id).await;
    assert_eq!(done.status, TaskStatus::Failed);
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    let t = mgr.get_task(task.id).unwrap();
    assert_eq!((t.turns, t.queue.len()), (1, 1));
}

#[tokio::test]
async fn mensagem_com_anexo_autonomia_e_modelo() {
    let mgr = manager(eco_lento("0"));
    let dir = tempfile::tempdir().unwrap();
    mgr.set_attachments_dir(dir.path().to_path_buf());
    let task = mgr.submit(spec()).unwrap();
    wait_terminal(&mgr, task.id).await;

    // O nome do cliente vira parte do nome guardado. Binário entra, sem tipo próprio, e a imagem confere pela
    // assinatura: a extensão sozinha não basta.
    let zip = mgr.save_attachment(task.id, Some("app.zip"), "application/zip", b"PK\x03\x04\x00").unwrap();
    assert!(zip.name.ends_with("-app.zip") && zip.mime == "application/octet-stream");
    let fake = mgr.save_attachment(task.id, Some("tela.png"), "image/png", b"<svg onload=alert(1)>").unwrap();
    assert_eq!(fake.mime, "application/octet-stream");
    let png = mgr.save_attachment(task.id, Some("../../tela.png"), "image/png", b"\x89PNG\r\n\x1a\n").unwrap();
    assert!(png.path.starts_with(&dir.path().display().to_string()) && png.name.ends_with("-tela.png"));
    let log = mgr.save_attachment(task.id, Some("erro do build.log"), "", b"falhou").unwrap();
    assert!(log.name.ends_with("-erro-do-build.log") && log.mime.starts_with("text/plain"));
    assert!(mgr.resolve_attachments(task.id, &["../../etc/passwd".into()]).is_err());
    // O tipo volta igual pelo nome guardado, que é só o que o cliente manda.
    let resolved = mgr.resolve_attachments(task.id, &[png.name.clone(), zip.name.clone(), fake.name.clone()]).unwrap();
    assert_eq!(resolved, [png.clone(), zip, fake]);

    let options = av_core::MessageOptions {
        attachments: resolved,
        autonomy: Some(av_core::Autonomy::Full),
        model: Some("opus".into()),
        effort: Some("high".into()),
        ..Default::default()
    };
    let bad = av_core::MessageOptions { effort: Some("high\" -x".into()), ..Default::default() };
    assert!(mgr.send_message_with(task.id, "veja".into(), bad).is_err());
    let sent = mgr.send_message_with(task.id, "veja".into(), options).unwrap();
    assert_eq!(
        (sent.spec.autonomy, sent.spec.model.as_deref(), sent.spec.effort.as_deref()),
        (av_core::Autonomy::Full, Some("opus"), Some("high"))
    );
    wait_terminal(&mgr, task.id).await;
    let events = mgr.events(task.id, None).unwrap();
    assert!(events.iter().any(|e| matches!(&e.kind, EventKind::UserMessage { attachments, .. } if attachments.len() == 3)));
    // A CLI recebeu a autonomia, o modelo e a pasta do anexo.
    assert!(events.iter().any(|e| matches!(&e.kind, EventKind::Message { text }
        if text.contains("--dangerously-skip-permissions") && text.contains("--model opus") && text.contains("--effort high") && text.contains("--add-dir"))));

    // Apagar a tarefa apaga os anexos.
    let attachments = mgr.attachments_dir(task.id);
    assert!(attachments.exists());
    mgr.delete_task(task.id).unwrap();
    assert!(!attachments.exists());
}

#[tokio::test]
async fn nome_da_tarefa_e_campo_do_usuario() {
    let mgr = manager(eco_lento("0.3"));
    let task = mgr.submit(spec()).unwrap();
    assert_eq!(mgr.rename_task(task.id, Some("  Conversa sobre testes ".into())).unwrap().title.as_deref(), Some("Conversa sobre testes"));
    // O fim do turno (gravado pelo `Runner`) mantém o nome.
    let done = wait_terminal(&mgr, task.id).await;
    assert_eq!(done.title.as_deref(), Some("Conversa sobre testes"));
    assert!(mgr.rename_task(task.id, Some("x".repeat(200))).is_err());
    assert_eq!(mgr.rename_task(task.id, Some(" ".into())).unwrap().title, None);
}

#[tokio::test]
async fn imagem_na_primeira_mensagem_passa_para_a_pasta_da_tarefa() {
    let mgr = manager(eco_lento("0"));
    let dir = tempfile::tempdir().unwrap();
    mgr.set_attachments_dir(dir.path().to_path_buf());
    let png = mgr.save_pending_attachment(Some("tela.png"), "image/png", b"\x89PNG\r\n\x1a\n").unwrap();
    assert!(std::path::Path::new(&png.path).components().any(|c| c.as_os_str() == "pending"), "{}", png.path);

    // Nome que não existe (ou fora da regra) recusa o envio inteiro.
    let missing = av_core::SubmitOptions { attachments: vec![format!("{}.png", "0".repeat(32))], ..Default::default() };
    assert!(mgr.submit_with(spec(), missing).is_err());
    let invalid = av_core::SubmitOptions { attachments: vec!["../segredo.png".into()], ..Default::default() };
    assert!(mgr.submit_with(spec(), invalid).is_err());

    let options = av_core::SubmitOptions { attachments: vec![png.name.clone()], ..Default::default() };
    let (task, created) = mgr.submit_with(spec(), options).unwrap();
    assert!(created);
    wait_terminal(&mgr, task.id).await;
    let moved = mgr.attachments_dir(task.id).join(&png.name);
    assert!(moved.is_file() && !std::path::Path::new(&png.path).exists());
    let events = mgr.events(task.id, None).unwrap();
    assert!(events.iter().any(|e| matches!(&e.kind, EventKind::UserMessage { attachments, .. }
        if attachments.len() == 1 && attachments[0].path == moved.display().to_string())));
    // A CLI recebeu a pasta e o caminho do anexo.
    assert!(events.iter().any(|e| matches!(&e.kind, EventKind::Message { text } if text.contains("--add-dir"))));
    // O mesmo anexo não serve duas vezes.
    let again = av_core::SubmitOptions { attachments: vec![png.name], ..Default::default() };
    assert!(mgr.submit_with(spec(), again).is_err());
}

#[tokio::test]
async fn anexos_da_primeira_mensagem_acompanham_agendamento_repeticao_e_reenvio() {
    fn first(mgr: &Manager, id: Uuid) -> Vec<av_core::Attachment> {
        mgr.events(id, None)
            .unwrap()
            .into_iter()
            .find_map(|e| match e.kind {
                EventKind::UserMessage { attachments, .. } => Some(attachments),
                _ => None,
            })
            .unwrap()
    }
    let bin = eco_lento("0");
    let mgr = manager(bin.clone());
    let dir = tempfile::tempdir().unwrap();
    mgr.set_attachments_dir(dir.path().to_path_buf());
    let log = mgr.save_pending_attachment(Some("erro.log"), "text/plain", b"falhou").unwrap();
    let at = chrono::Utc::now() + chrono::Duration::milliseconds(300);
    let scheduled = TaskSpec { start_at: Some(at), repeat_daily: true, ..spec() };
    let options = av_core::SubmitOptions { attachments: vec![log.name], ..Default::default() };
    let (task, _) = mgr.submit_with(scheduled, options).unwrap();
    let done = wait_terminal(&mgr, task.id).await;
    assert_eq!(first(&mgr, task.id).len(), 1);

    // O reenvio e a próxima repetição levam cópias próprias, que sobrevivem à original.
    let retry = mgr.retry(task.id).unwrap();
    wait_terminal(&mgr, retry.id).await;
    let copied = first(&mgr, retry.id);
    assert!(copied.len() == 1 && copied[0].name.ends_with("-erro.log"));
    assert_eq!(std::fs::read(&copied[0].path).unwrap(), b"falhou");
    let next = mgr
        .list_tasks(10, None, &all())
        .unwrap()
        .into_iter()
        .find(|t| t.id != task.id && t.spec.start_at.is_some())
        .expect("próxima repetição");
    let files = std::fs::read_dir(mgr.attachments_dir(next.id)).unwrap();
    assert!(files.flatten().any(|f| f.file_name().to_string_lossy().ends_with("-erro.log")));
    mgr.cancel(next.id).unwrap();

    // Daemon reiniciado antes da hora: a agendada ainda leva o anexo.
    let store = Store::in_memory().unwrap();
    let mut waiting = done;
    waiting.status = TaskStatus::Queued;
    waiting.started_at = None;
    waiting.finished_at = None;
    waiting.spec.repeat_daily = false;
    store.save_task(&waiting).unwrap();
    let restarted = manager_with_store(store, bin);
    restarted.set_attachments_dir(dir.path().to_path_buf());
    assert_eq!(restarted.resume_scheduled().unwrap(), 1);
    wait_terminal(&restarted, waiting.id).await;
    assert_eq!(first(&restarted, waiting.id).len(), 1);
}

#[tokio::test]
async fn limite_de_tarefas_dos_terminais_conta_so_fila_e_rodando() {
    let dir = plain_dir();
    let cwd = av_core::paths::canonicalize(&dir).unwrap().display().to_string();
    let store = Store::in_memory().unwrap();
    let project: av_core::Project = serde_json::from_value(serde_json::json!({
        "id": Uuid::new_v4(), "name": "p", "path": cwd, "created_at": "2026-11-24T10:00:00Z"
    })).unwrap();
    store.insert_project(&project).unwrap();
    let limit = av_core::Limits::default().max_active;
    for status in [TaskStatus::Waiting, TaskStatus::Blocked] {
        for _ in 0..limit {
            let mut task = parked(status, None, &cwd);
            task.terminal = Some(av_core::model::TerminalOrigin { session: "sessao-um".into(), client: "kiro-cli".into(), project: project.id });
            store.save_task(&task).unwrap();
        }
    }
    let mgr = manager_with_store(store, fake_claude(ORCHESTRATED));
    let caller = mgr.terminal_caller("sessao-um", "kiro-cli", &cwd).unwrap().unwrap();
    let ask = |prompt: &str| mgr.delegate_from_terminal(&caller, av_core::Delegation { isolated: Some(false), ..delegation(prompt) });
    let open: Vec<_> = (0..limit).map(|_| ask("espera").unwrap().id).collect();
    for id in &open {
        running(&mgr, *id).await;
    }
    let queued = ask("espera").unwrap();
    assert_eq!(mgr.queue_position(&queued), Some(1));
    for id in open.into_iter().chain([queued.id]) {
        mgr.cancel(id).unwrap();
        wait_terminal(&mgr, id).await;
    }
    cleanup(dir);
}

#[tokio::test]
async fn terminal_delega_no_teto_do_projeto_e_so_alcanca_a_propria_sessao() {
    use av_core::{Autonomy, orchestration::call_from_terminal};
    let mgr = manager(eco_lento("0"));
    let dir = tempfile::tempdir().unwrap();
    let path = av_core::paths::canonicalize(dir.path()).unwrap().display().to_string();
    let project = mgr.add_project(&path, None).unwrap();
    let caller = |session: &str| mgr.terminal_caller(session, "kiro-cli", &path).unwrap();

    // Sem escolha, o teto é total; fora de um projeto não há delegação; desligar é gravado.
    assert_eq!(caller("sessao-um").unwrap().ceiling, Autonomy::Full);
    mgr.set_terminal_delegation(project.id, None).unwrap();
    assert!(caller("sessao-um").is_none());
    assert!(mgr.set_terminal_delegation(Uuid::new_v4(), Some(Autonomy::Full)).is_err());
    mgr.set_terminal_delegation(project.id, Some(Autonomy::Full)).unwrap();
    assert!(caller("curta").is_none() && caller("com espaco e /").is_none());
    assert!(mgr.terminal_caller("sessao-um", "x", "/").unwrap().is_none());
    let one = caller("sessao-um").unwrap();

    let ask = |extra: serde_json::Value| {
        let mut args = serde_json::json!({ "agent": "claude", "prompt": "oi", "isolated": false });
        args.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        args
    };
    let id = |text: String| serde_json::from_str::<serde_json::Value>(&text).unwrap()["id"].as_str().unwrap().parse::<Uuid>().unwrap();
    // A lista curta não traz o catálogo de modelos; ele só vem pedido, por agent.
    let list = |args: serde_json::Value| {
        let (mgr, one) = (mgr.clone(), one.clone());
        async move { call_from_terminal(&mgr, &one, "list_agents", &args).await }
    };
    let short: serde_json::Value = serde_json::from_str(&list(serde_json::json!({})).await.unwrap()).unwrap();
    assert!(short["agents"][0]["models"].is_null() && short["presets"].as_array().is_some_and(|p| !p.is_empty()));
    let models: serde_json::Value = serde_json::from_str(&list(serde_json::json!({ "agent": "claude" })).await.unwrap()).unwrap();
    assert!(models["models"].is_array() && models["presets"].is_null());
    assert!(list(serde_json::json!({ "agent": "outro" })).await.is_err());
    // A tarefa é de topo e guarda de onde saiu.
    let first = id(call_from_terminal(&mgr, &one, "delegate", &ask(serde_json::json!({ "autonomy": "full" }))).await.unwrap());
    let task = mgr.get_task(first).unwrap();
    assert_eq!((task.spec.autonomy, task.parent_id), (Autonomy::Full, None));
    let origin = task.terminal.clone().unwrap();
    assert_eq!((origin.client.as_str(), origin.project), ("kiro-cli", project.id));
    wait_terminal(&mgr, first).await;
    assert!(mgr.get_task(first).unwrap().terminal.is_some(), "o fim do turno mantém a origem");
    // O reenvio é do usuário: não volta para a sessão.
    assert_eq!(mgr.retry(first).unwrap().terminal, None);

    // Outra sessão e uma tarefa qualquer ficam fora de alcance.
    let two = caller("sessao-dois").unwrap();
    let mine = mgr.submit(TaskSpec { cwd: path.clone(), ..spec() }).unwrap();
    for (who, target) in [(&two, first), (&one, mine.id)] {
        for tool in ["result", "send", "cancel", "merge", "discard"] {
            let args = serde_json::json!({ "id": target.to_string(), "message": "x" });
            assert!(call_from_terminal(&mgr, who, tool, &args).await.unwrap_err().contains("nenhuma subtarefa sua"), "{tool}");
        }
        let review = ask(serde_json::json!({ "review": target.to_string() }));
        assert!(call_from_terminal(&mgr, who, "delegate", &review).await.is_err());
    }
    // A tarefa de outra sessão do terminal (a mesma CLI reiniciada) segue fora de alcance, mas o erro diz por quê e
    // por onde seguir; a do usuário, de fora dos terminais, não ganha a explicação. Um começo curto não confirma nada.
    let args = |id: &str| serde_json::json!({ "id": id });
    let other = call_from_terminal(&mgr, &two, "result", &args(&first.to_string()[..8])).await.unwrap_err();
    assert!(other.contains("outra sessão do terminal") && other.contains(&format!("av show {}", &first.to_string()[..8])), "{other}");
    assert!(!other.contains("status") && !other.contains(&first.to_string()), "só confirma que existe: {other}");
    let short = call_from_terminal(&mgr, &two, "result", &args(&first.to_string()[..4])).await.unwrap_err();
    assert!(!short.contains("outra sessão"), "{short}");
    let user = call_from_terminal(&mgr, &one, "result", &args(&mine.id.to_string())).await.unwrap_err();
    assert!(!user.contains("outra sessão"), "{user}");
    assert!(call_from_terminal(&mgr, &two, "wait", &serde_json::json!({})).await.is_err());
    assert!(call_from_terminal(&mgr, &one, "delegate", &ask(serde_json::json!({ "work_item": Uuid::new_v4() }))).await.is_err());

    // Com o teto em `full`, só o pedido explícito chega lá.
    mgr.set_terminal_delegation(project.id, Some(Autonomy::Full)).unwrap();
    let full = caller("sessao-um").unwrap();
    let plain = id(call_from_terminal(&mgr, &full, "delegate", &ask(serde_json::json!({}))).await.unwrap());
    assert_eq!(mgr.get_task(plain).unwrap().spec.autonomy, Autonomy::Full);
    let high = id(call_from_terminal(&mgr, &full, "delegate", &ask(serde_json::json!({ "autonomy": "full" }))).await.unwrap());
    assert_eq!(mgr.get_task(high).unwrap().spec.autonomy, Autonomy::Full);
    wait_terminal(&mgr, high).await;

    // Baixar o teto vale para as que já existem; desligar tira tudo.
    mgr.set_terminal_delegation(project.id, Some(Autonomy::ReadOnly)).unwrap();
    let low = caller("sessao-um").unwrap();
    for tool in ["send", "merge"] {
        let args = serde_json::json!({ "id": high.to_string(), "message": "x" });
        assert!(call_from_terminal(&mgr, &low, tool, &args).await.unwrap_err().contains("não permite mais"), "{tool}");
    }
    mgr.set_terminal_delegation(project.id, None).unwrap();
    assert!(caller("sessao-um").is_none());
}

/// `AV_MAX_TREE_TASKS` conta só o que foi criado na janela (`AV_TREE_TASKS_WINDOW_HOURS`): as tarefas antigas da
/// sessão não contam e as novas contam; com a janela em 0, todas contam.
#[tokio::test]
async fn limite_de_subtarefas_conta_so_as_criadas_na_janela() {
    let dir = tempfile::tempdir().unwrap();
    let cwd = av_core::paths::canonicalize(dir.path()).unwrap().display().to_string();
    let bin = fake_claude(ORCHESTRATED);
    let open = |window: u32| {
        let store = Store::in_memory().unwrap();
        let project: av_core::Project = serde_json::from_value(serde_json::json!({
            "id": Uuid::new_v4(), "name": "p", "path": cwd, "created_at": "2026-11-24T10:00:00Z"
        })).unwrap();
        store.insert_project(&project).unwrap();
        // Duas tarefas da sessão de ontem, já paradas.
        for _ in 0..2 {
            let mut old = parked(TaskStatus::Completed, None, &cwd);
            old.created_at = chrono::Utc::now() - chrono::Duration::hours(25);
            old.terminal = Some(av_core::model::TerminalOrigin { session: "sessao-um".into(), client: "kiro-cli".into(), project: project.id });
            store.save_task(&old).unwrap();
        }
        let limits = av_core::Limits { max_tree_tasks: 2, tree_tasks_window_hours: window, ..av_core::Limits::default() };
        Manager::with_limits(store, HashMap::from([(AgentKind::ClaudeCode, bin.clone())]), limits).unwrap()
    };
    let ask = |mgr: &Manager| {
        let caller = mgr.terminal_caller("sessao-um", "kiro-cli", &cwd).unwrap().unwrap();
        mgr.delegate_from_terminal(&caller, av_core::Delegation { isolated: Some(false), ..delegation("oi") })
    };

    // Na janela de 24 h, as de ontem ficam de fora: cabem duas novas, e a terceira é recusada dizendo a janela.
    let mgr = open(24);
    let fresh = [ask(&mgr).unwrap().id, ask(&mgr).unwrap().id];
    let err = ask(&mgr).unwrap_err().to_string();
    assert!(err.contains("2 subtarefas nesta sessão nas últimas 24 h (limite 2"), "{err}");
    assert!(err.contains("deixam de contar") && err.contains("AV_TREE_TASKS_WINDOW_HOURS"), "{err}");
    for id in fresh {
        wait_terminal(&mgr, id).await;
    }

    // Com 0, contam todas: as de ontem já enchem o limite.
    let mgr = open(0);
    let err = ask(&mgr).unwrap_err().to_string();
    assert!(err.contains("2 subtarefas nesta sessão (limite 2") && !err.contains("AV_TREE_TASKS_WINDOW_HOURS"), "{err}");
}

/// Espera no barramento o fim do job `id`.
async fn job_finished(rx: &mut tokio::sync::broadcast::Receiver<BusMessage>, id: Uuid) -> av_core::jobs::Job {
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if let Ok(BusMessage::JobChanged(job)) = rx.recv().await
                && job.id == id
                && job.status.is_finished()
            {
                return job;
            }
        }
    })
    .await
    .expect("o job não terminou")
}

#[tokio::test]
async fn job_roda_em_segundo_plano_e_publica_o_fim() {
    use av_core::jobs::{JobSpec, JobStatus};
    let mgr = manager(fake_claude("exit 0"));
    let mut rx = mgr.subscribe();
    let (tx, rx_go) = tokio::sync::oneshot::channel::<()>();
    let job = mgr.start_job(JobSpec::new("teste.ok", "a").subject("Alvo"), move |handle| async move {
        handle.progress(1, 2, None);
        handle.cost(Some(0.5));
        rx_go.await.ok();
        Ok(Some(serde_json::json!({ "entry": "x" })))
    });
    assert_eq!(job.status, JobStatus::Running);
    // Pedir o mesmo de novo devolve o job em andamento.
    let again = mgr.start_job(JobSpec::new("teste.ok", "a"), |_| async { Ok(None) });
    assert_eq!(again.id, job.id);
    assert_eq!(mgr.jobs().len(), 1);
    tx.send(()).unwrap();
    let done = job_finished(&mut rx, job.id).await;
    assert_eq!(done.status, JobStatus::Done);
    assert_eq!(done.cost_usd, Some(0.5));
    assert_eq!(done.result, Some(serde_json::json!({ "entry": "x" })));
    assert_eq!(mgr.job(job.id).unwrap().status, JobStatus::Done);
}

#[tokio::test]
async fn job_cancelado_para_no_ponto_seguro_e_panico_vira_falha() {
    use av_core::jobs::{JobSpec, JobStatus};
    let mgr = manager(fake_claude("exit 0"));
    let mut rx = mgr.subscribe();
    let job = mgr.start_job(JobSpec::new("teste.cancelar", "").cancellable(), |handle| async move {
        while !handle.is_cancelled() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        handle.check_cancelled()?;
        Ok(None)
    });
    assert!(mgr.cancel_job(job.id).unwrap().cancel_requested);
    assert_eq!(job_finished(&mut rx, job.id).await.status, JobStatus::Cancelled);
    assert!(mgr.cancel_job(job.id).is_err());

    let fixed = mgr.start_job(JobSpec::new("teste.fixo", ""), |_| async { Ok(None) });
    assert!(matches!(mgr.cancel_job(fixed.id), Err(av_core::ManagerError::Invalid(_)) | Err(av_core::ManagerError::Conflict(_))));

    let panics = mgr.start_job(JobSpec::new("teste.panico", ""), |_| async { panic!("quebrou") });
    let failed = job_finished(&mut rx, panics.id).await;
    assert_eq!(failed.status, JobStatus::Failed);
    assert!(failed.error.unwrap().contains("parou sem terminar"));
}

#[tokio::test]
async fn panorama_do_planejamento_liga_a_execucao_ao_item() {
    use av_core::work::{WorkFields, WorkKind};
    let root = tempfile::tempdir().unwrap();
    let mgr = manager(fake_claude(r#"echo '{"type":"result","subtype":"success","result":"ok"}'"#));
    let project = mgr.add_project(root.path().to_str().unwrap(), None).unwrap();
    let feature = mgr.create_work_item(project.id, WorkKind::Feature, WorkFields { title: "Busca".into(), ..Default::default() }).unwrap();
    let item = mgr.create_work_item(project.id, WorkKind::Task,
        WorkFields { title: "Índice".into(), parent_id: Some(feature.id), ..Default::default() }).unwrap();
    let avulsa = mgr.submit(TaskSpec { cwd: project.path.clone(), ..spec() }).unwrap();
    let (execucao, _) = mgr.submit_with(TaskSpec { cwd: project.path.clone(), ..spec() },
        av_core::SubmitOptions { work_id: Some(item.id), ..Default::default() }).unwrap();
    wait_terminal(&mgr, avulsa.id).await;
    wait_terminal(&mgr, execucao.id).await;

    let overview = mgr.work_overview().unwrap();
    assert_eq!(overview.items.iter().map(|i| i.id).collect::<Vec<_>>(), [feature.id, item.id]);
    assert_eq!(overview.executions.len(), 1, "a execução avulsa não tem item");
    assert_eq!((overview.executions[0].execution_id, overview.executions[0].item_id), (execucao.id, item.id));
}

/// Codex falso: cada turno informa o total da sessão, como a CLI real.
#[tokio::test]
async fn tokens_acumulados_do_codex_contam_uma_vez_e_o_contexto_vem_da_sessao() {
    let dir = tempfile::tempdir().unwrap();
    let codex = av_fake_cli::sh(&dir.path().join("codex"), r#"cat >/dev/null
case "$*" in *resume*) total=150 ;; *) total=100 ;; esac
echo '{"type":"thread.started","thread_id":"thread-acumula"}'
echo "{\"type\":\"turn.completed\",\"usage\":{\"input_tokens\":$total,\"cached_input_tokens\":0,\"output_tokens\":10}}""#);
    let home = dir.path().join("home");
    let day = home.join("sessions").join(chrono::Local::now().format("%Y/%m/%d").to_string());
    std::fs::create_dir_all(&day).unwrap();
    let file = day.join("rollout-2026-11-24T00-00-00-thread-acumula.jsonl");
    // A hora da medida: depois do começo dos dois primeiros turnos e antes do terceiro.
    let count = |total: u64, at: chrono::DateTime<chrono::Utc>| format!(r#"{{"timestamp":"{}","type":"event_msg","payload":{{"type":"token_count","info":{{"total_token_usage":{{"input_tokens":{total},"cached_input_tokens":0,"output_tokens":10}},"last_token_usage":{{"total_tokens":42}},"model_context_window":258400}}}}}}"#, at.to_rfc3339());
    std::fs::write(&file, count(100, chrono::Utc::now() + chrono::Duration::hours(1))).unwrap();
    let mgr = Manager::with_binaries(Store::in_memory().unwrap(), HashMap::from([(AgentKind::Codex, codex), (AgentKind::Omp, PathBuf::from("/nao/existe/omp"))])).unwrap();
    mgr.set_codex_home(home);
    let task = mgr.submit(TaskSpec { agent: AgentKind::Codex, ..spec() }).unwrap();
    let first = wait_terminal(&mgr, task.id).await;
    assert_eq!(first.tokens.unwrap().input, 100);
    let context = first.context.expect("contexto lido da sessão");
    assert_eq!((context.used, context.window), (42, Some(258_400)));
    let logged = |id| kinds(&mgr, id).iter().filter(|e| **e == EventKind::Context { used: Some(42), window: Some(258_400) }).count();
    assert_eq!(logged(task.id), 1);
    mgr.send_message(task.id, "e agora?".into()).unwrap();
    let done = wait_terminal(&mgr, task.id).await;
    assert_eq!((done.tokens.unwrap().input, done.tokens.unwrap().output), (150, 10));
    assert_eq!(done.usage_by_model.iter().map(|u| u.tokens.input).sum::<u64>(), 150);
    assert_eq!(logged(task.id), 2, "um por turno, mesmo igual ao anterior");

    // O turno que não chamou o modelo não herda a medida do anterior, que continua no medidor da conversa.
    std::fs::write(&file, count(150, chrono::Utc::now())).unwrap();
    mgr.send_message(task.id, "sem modelo".into()).unwrap();
    let last = wait_terminal(&mgr, task.id).await;
    assert_eq!((last.turns, last.context), (3, Some(context)));
    assert_eq!(logged(task.id), 2);
    let rows = mgr.context_history(&Default::default(), None, Some(task.id), Default::default()).unwrap().turns;
    assert_eq!(rows.iter().map(|t| (t.context.turn, t.context.end)).collect::<Vec<_>>(), [(1, Some(42)), (2, Some(42))]);
}

/// O uso do turno ainda é lido da sessão quando o cancelamento chega: ele vale como no meio do turno.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn cancelar_enquanto_o_uso_do_turno_e_lido_nao_se_perde() {
    let dir = tempfile::tempdir().unwrap();
    let codex = av_fake_cli::sh(&dir.path().join("codex"), r#"cat >/dev/null
echo '{"type":"thread.started","thread_id":"thread-lenta"}'
echo '{"type":"turn.completed","usage":{"input_tokens":100,"cached_input_tokens":0,"output_tokens":10}}'"#);
    let home = dir.path().join("home");
    let day = home.join("sessions/2026/11/24");
    std::fs::create_dir_all(&day).unwrap();
    // Um FIFO: a leitura da sessão só anda quando alguém o abre para escrever.
    let file = day.join("rollout-2026-11-24T00-00-00-thread-lenta.jsonl");
    assert!(std::process::Command::new("mkfifo").arg(&file).status().unwrap().success());
    let mgr = Manager::with_binaries(Store::in_memory().unwrap(), HashMap::from([(AgentKind::Codex, codex), (AgentKind::Omp, PathBuf::from("/nao/existe/omp"))])).unwrap();
    mgr.set_codex_home(home);
    let id = mgr.submit(TaskSpec { agent: AgentKind::Codex, ..spec() }).unwrap().id;
    while !kinds(&mgr, id).iter().any(|e| matches!(e, EventKind::Result { .. })) {
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    // A CLI sai logo depois do `result`, e a leitura fica presa no FIFO.
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    assert_eq!(mgr.get_task(id).unwrap().status, TaskStatus::Running);
    mgr.cancel(id).unwrap();
    drop(std::fs::OpenOptions::new().write(true).open(&file).unwrap());
    assert_eq!(wait_terminal(&mgr, id).await.status, TaskStatus::Cancelled);
}

/// Antigravity falso: o `result` informa o total da conversa, como a CLI real (`num_turns` conta os turnos), e o
/// prompt chega pelo stdin como uma mensagem `stream-json`.
#[tokio::test]
async fn tokens_acumulados_do_antigravity_contam_uma_vez() {
    let dir = tempfile::tempdir().unwrap();
    let agy = av_fake_cli::sh(&dir.path().join("agy"), r#"read line
case "$line" in *'"event":"user"'*) ;; *) echo "stdin inesperado: $line" >&2; exit 3 ;; esac
case "$*" in *--conversation*) total=150 ;; *) total=100 ;; esac
echo '{"event":"init","conversation_id":"conv-acumula","init":{"cwd":"/p","tools":[],"permission_mode":"request-review"}}'
echo '{"event":"step_update","step_update":{"step_index":1,"state":"DONE","step_type":"agent_response","text_delta":"feito","usage":{"input_tokens":5,"output_tokens":10,"cache_read_tokens":0}}}'
echo "{\"event\":\"result\",\"result\":{\"conversation_id\":\"conv-acumula\",\"status\":\"SUCCESS\",\"response\":\"feito\",\"usage\":{\"input_tokens\":$total,\"output_tokens\":10,\"cache_read_tokens\":0}}}""#);
    let mgr = Manager::with_binaries(Store::in_memory().unwrap(), HashMap::from([(AgentKind::Agy, agy), (AgentKind::Omp, PathBuf::from("/nao/existe/omp"))])).unwrap();
    let task = mgr.submit(TaskSpec { agent: AgentKind::Agy, ..spec() }).unwrap();
    let first = wait_terminal(&mgr, task.id).await;
    assert!(first.status.succeeded(), "{:?}", first.failure);
    assert_eq!(first.session_id.as_deref(), Some("conv-acumula"));
    assert_eq!(first.summary.as_deref(), Some("feito"));
    assert_eq!(first.tokens.unwrap().input, 100);
    mgr.send_message(task.id, "e agora?".into()).unwrap();
    let done = wait_terminal(&mgr, task.id).await;
    assert_eq!((done.tokens.unwrap().input, done.tokens.unwrap().output), (150, 10));
}

#[tokio::test]
async fn imagem_de_ferramenta_vai_para_a_pasta_de_anexos_e_o_banco_guarda_so_o_nome() {
    // Um PNG de 1×1 de verdade e um "PNG" que não é imagem: só o primeiro fica.
    let png = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";
    let fake = "PHN2ZyBvbmxvYWQ9YWxlcnQoMSk+"; // <svg onload=alert(1)>
    let bin = fake_claude(&format!(
        r#"read prompt
echo '{{"type":"system","subtype":"init","session_id":"sess-img"}}'
echo '{{"type":"assistant","message":{{"content":[{{"type":"tool_use","id":"t1","name":"Read","input":{{"file_path":"tela.png"}}}}]}}}}'
echo '{{"type":"user","message":{{"content":[{{"type":"tool_result","tool_use_id":"t1","content":[{{"type":"image","source":{{"type":"base64","media_type":"image/png","data":"{png}"}}}},{{"type":"image","source":{{"type":"base64","media_type":"image/png","data":"{fake}"}}}},{{"type":"image","source":{{"type":"base64","media_type":"image/jpeg","data":"{png}"}}}}]}}]}}}}'
echo '{{"type":"result","subtype":"success","is_error":false,"result":"vi"}}'"#
    ));
    let mgr = manager(bin);
    let dir = tempfile::tempdir().unwrap();
    mgr.set_attachments_dir(dir.path().to_path_buf());
    let task = mgr.submit(spec()).unwrap();
    wait_terminal(&mgr, task.id).await;

    let events = mgr.events(task.id, None).unwrap();
    let images = events
        .iter()
        .find_map(|e| match &e.kind {
            EventKind::ToolResult { images, .. } => Some(images.clone()),
            _ => None,
        })
        .expect("tool_result gravado");
    // A mesma imagem duas vezes vira um arquivo só, com o tipo dos bytes (não o `image/jpeg` que a ferramenta disse).
    assert_eq!(images.len(), 2, "{images:?}");
    assert!(images.iter().all(|i| i.mime == "image/png" && i.data.is_none() && i.name.ends_with("-ferramenta.png")));
    assert_eq!(images[0].name, images[1].name);
    let (path, mime) = mgr.attachment_file(task.id, &images[0].name).unwrap();
    assert_eq!(mime, "image/png");
    assert!(std::fs::read(path).unwrap().starts_with(b"\x89PNG\r\n\x1a\n"));
    // Nem o base64 nem o falso ficam no log.
    let log = serde_json::to_string(&events).unwrap();
    assert!(!log.contains(png) && !log.contains(fake));
    assert_eq!(std::fs::read_dir(mgr.attachments_dir(task.id)).unwrap().count(), 1);
}

#[tokio::test]
async fn espaco_que_divide_pastas_da_as_outras_a_tarefa_e_ignora_o_pedido() {
    let m = manager(fake_claude("exit 0"));
    let dir = tempfile::tempdir().unwrap();
    let add = |name: &str| {
        let path = dir.path().join(name);
        std::fs::create_dir(&path).unwrap();
        m.add_project(path.to_str().unwrap(), None).unwrap()
    };
    let (front, back, fora) = (add("front"), add("back"), add("fora"));
    let mut space = m.save_workspace(None, av_core::Workspace {
        name: "Loja".into(), projects: vec![front.id, back.id], ..Default::default()
    }).unwrap();
    let dirs = || {
        let mut s = spec();
        s.cwd = front.path.clone();
        // Quem envia não escolhe pastas.
        s.shared_dirs = vec![fora.path.clone()];
        m.prepare_spec_for_tests(s).unwrap().shared_dirs
    };
    assert!(dirs().is_empty(), "desligado por padrão");
    space.shared_folders = true;
    m.save_workspace(Some(space.id), space).unwrap();
    assert_eq!(dirs(), vec![back.path.clone()]);
    std::fs::remove_dir(&back.path).unwrap();
    assert!(dirs().is_empty(), "pasta que sumiu fica de fora");
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&fora.path, &back.path).unwrap();
        assert!(dirs().is_empty(), "um link não redireciona a pasta cadastrada");
    }
}

#[tokio::test]
async fn conversa_no_espaco_leva_as_outras_pastas_e_o_mapa_do_cadastro() {
    let m = manager(fake_claude("exit 0"));
    let dir = tempfile::tempdir().unwrap();
    let add = |name: &str| {
        let path = dir.path().join(name);
        std::fs::create_dir(&path).unwrap();
        m.add_project(path.to_str().unwrap(), None).unwrap()
    };
    let (front, back, fora) = (add("front"), add("back"), add("fora"));
    // `shared_folders` desligado: a conversa no espaço é a escolha explícita (ADR 0056).
    let space = m.save_workspace(None, av_core::Workspace {
        name: "Loja".into(), projects: vec![front.id, back.id], instructions: "Contrato em docs/api.md".into(),
        ..Default::default()
    }).unwrap();
    m.save_workspace(None, av_core::Workspace {
        name: "Outro".into(), projects: vec![front.id, fora.id], shared_folders: true, ..Default::default()
    }).unwrap();
    let input = |cwd: &str| av_core::WorkspaceChatInput {
        prompt: "onde o front chama a rota?".into(), agent: av_core::AgentKind::ClaudeCode, model: None, effort: None, account: None,
        autonomy: av_core::Autonomy::ReadOnly, cwd: cwd.into(), attachments: Vec::new(),
    };
    assert!(m.open_workspace_chat(space.id, input(&fora.path)).is_err(), "pasta fora do espaço");
    assert!(m.open_workspace_chat(Uuid::new_v4(), input(&front.path)).is_err(), "espaço que não existe");
    let task = m.open_workspace_chat(space.id, input(&front.path)).unwrap();
    assert!(task.spec.chat);
    assert_eq!(task.spec.shared_dirs, vec![back.path.clone()]);
    assert_eq!(task.meta.get("workspace.id"), Some(&space.id.to_string()));
    let text = task.spec.instructions.unwrap_or_default();
    assert!(text.contains("espaço de trabalho \"Loja\""), "{text}");
    assert!(text.contains(&format!("- front (pasta desta conversa): {}", front.path)), "{text}");
    assert!(text.contains(&format!("- back: {}", back.path)), "{text}");
    assert!(text.contains("Contrato em docs/api.md"), "{text}");
    assert!(!text.contains(&fora.path), "{text}");
    // O reenvio leva as mesmas pastas, e não as do cadastro (o outro espaço compartilha a de fora).
    assert_eq!(m.retry(task.id).unwrap().spec.shared_dirs, vec![back.path.clone()]);
}

#[tokio::test]
async fn workspace_compartilhado_preserva_origem_e_filtra_antes_do_limite() {
    let m = manager(fake_claude("exit 0"));
    let dir = tempfile::tempdir().unwrap();
    let nested = dir.path().join("api");
    std::fs::create_dir(&nested).unwrap();
    let front = m.add_project(dir.path().to_str().unwrap(), None).unwrap();
    let api = m.add_project(nested.to_str().unwrap(), None).unwrap();
    let create = |name: &str| m.save_workspace(None, av_core::Workspace {
        name: name.into(), projects: vec![front.id], instructions: name.into(), paused: true, ..Default::default()
    }).unwrap();
    let loja = create("Loja");
    let mut admin = create("Admin");
    let mut invalid = admin.clone();
    invalid.revision = u32::MAX;
    assert!(m.save_workspace(Some(admin.id), invalid).is_err());
    let mut missing = admin.clone();
    missing.projects = vec![Uuid::new_v4()];
    assert!(m.save_workspace(Some(admin.id), missing).is_err());
    assert!(m.share_workspace(front.id, front.id).is_ok_and(|same| !same));
    assert_eq!(m.workspaces().unwrap().into_iter().find(|w| w.id == admin.id).unwrap().projects, [front.id]);
    let effective = || m.effective_project(front.clone()).unwrap();
    assert_eq!(effective().instructions, "Loja");
    assert!(admin.primary_for.is_empty());
    assert!(m.set_workspace_source(api.id, Some(admin.id)).is_err());
    m.set_workspace_source(front.id, Some(admin.id)).unwrap();
    assert_eq!(effective().instructions, "Admin");
    let mut request = spec();
    request.prompt = "contrato compartilhado".into();
    request.cwd = front.path.clone();
    let first = m.submit(request.clone()).unwrap();
    assert!(first.spec.instructions.unwrap().contains("Admin"));
    m.set_project_paused(api.id, true).unwrap();
    request.cwd = api.path.clone();
    let second = m.submit(request).unwrap();
    let ids = |scope| m.list_tasks(1, None, &TaskFilter { project: Some(scope), ..Default::default() }).unwrap()
        .into_iter().map(|t| t.id).collect::<Vec<_>>();
    assert_eq!(ids(ProjectScope::Workspace(loja.id)), [first.id]);
    let found = m.search_scope("contrato", 1, Some(ProjectScope::Workspace(loja.id))).unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].task.id, first.id);
    assert_eq!(ids(ProjectScope::Unassigned), [second.id]);
    let includes = m.scope_matcher(ProjectScope::Project(front.id)).unwrap();
    assert!(includes(&front.path));
    assert!(!includes(&api.path));
    assert!(ids(ProjectScope::Workspace(Uuid::new_v4())).is_empty());
    admin.projects.clear();
    m.save_workspace(Some(admin.id), admin.clone()).unwrap();
    assert!(m.save_workspace(Some(admin.id), admin).is_err());
    assert!(effective().instructions.is_empty());
    assert!(effective().paused);
    m.delete_workspace(loja.id).unwrap();
    assert!(!effective().paused);
    assert!(m.project(front.id).is_ok());
    assert!(m.get_task(first.id).is_ok());
}

#[tokio::test]
async fn coordenadora_retoma_uma_vez_apos_aceite_pausa_e_reinicio() {
    use av_core::work::{WorkAction, WorkFields, WorkKind};
    let root = tempfile::tempdir().unwrap();
    let bin = fake_claude(r#"echo '{"type":"system","subtype":"init","session_id":"sessao","model":"fake"}'
echo '{"type":"result","subtype":"success","result":"ok"}'"#);
    let db = root.path().join("av.db");
    let open = |store| Manager::with_binaries(store, HashMap::from([(AgentKind::ClaudeCode, bin.clone())])).unwrap();
    let mgr = open(Store::open(&db).unwrap());
    let project = mgr.add_project(root.path().to_str().unwrap(), None).unwrap();
    let new = |kind, title: &str, parent_id, dependencies| mgr.create_work_item(project.id, kind, WorkFields {
        title: title.into(), parent_id, dependencies, ..Default::default()
    }).unwrap().id;
    let feature = new(WorkKind::Feature, "Feature", None, vec![]);
    let a = new(WorkKind::Task, "A", Some(feature), vec![]);
    let b = new(WorkKind::Task, "B", Some(feature), vec![]);
    let c = new(WorkKind::Task, "C", Some(feature), vec![a, b]);
    let lead = mgr.submit_with(TaskSpec { cwd: project.path.clone(), autonomy: Autonomy::Full, ..spec() },
        av_core::SubmitOptions { work_id: Some(feature), ..Default::default() }).unwrap().0.id;
    assert_eq!(wait_terminal(&mgr, lead).await.turns, 1);
    mgr.transition_work_item(project.id, a, WorkAction::Accept, false).unwrap();
    assert_eq!(mgr.get_task(lead).unwrap().turns, 1);
    mgr.set_project_paused(project.id, true).unwrap();
    mgr.transition_work_item(project.id, b, WorkAction::Accept, false).unwrap();
    assert_eq!(mgr.get_task(lead).unwrap().turns, 1);
    mgr.shutdown().await;
    drop(mgr);
    let mgr = open(reopen(&db).await);
    mgr.resume_deliveries();
    assert_eq!(mgr.get_task(lead).unwrap().turns, 1);
    mgr.set_project_paused(project.id, false).unwrap();
    mgr.resume_deliveries();
    assert_eq!(wait_terminal(&mgr, lead).await.turns, 2);
    assert!(serde_json::to_string(&mgr.events(lead, None).unwrap()).unwrap().contains(&c.to_string()));
    mgr.transition_work_item(project.id, b, WorkAction::Accept, false).unwrap();
    mgr.shutdown().await;
    drop(mgr);
    let mgr = open(reopen(&db).await);
    mgr.resume_deliveries();
    assert_eq!(mgr.get_task(lead).unwrap().turns, 2);
}

#[tokio::test]
async fn coordenadora_cancelada_ou_com_plano_editado_nao_retoma() {
    use av_core::work::{WorkAction, WorkFields, WorkKind};
    let root = tempfile::tempdir().unwrap();
    let mgr = manager(fake_claude(r#"echo '{"type":"system","subtype":"init","session_id":"sessao","model":"fake"}'
echo '{"type":"result","subtype":"success","result":"ok"}'"#));
    let project = mgr.add_project(root.path().to_str().unwrap(), None).unwrap();
    for cancel in [true, false] {
        let new = |kind, title: &str, parent_id, dependencies| mgr.create_work_item(project.id, kind, WorkFields {
            title: title.into(), parent_id, dependencies, ..Default::default()
        }).unwrap();
        let feature = new(WorkKind::Feature, "Feature", None, vec![]);
        let a = new(WorkKind::Task, "A", Some(feature.id), vec![]);
        let b = new(WorkKind::Task, "B", Some(feature.id), vec![a.id]);
        let lead = mgr.submit_with(TaskSpec { cwd: project.path.clone(), autonomy: Autonomy::Full, ..spec() },
            av_core::SubmitOptions { work_id: Some(feature.id), ..Default::default() }).unwrap().0.id;
        wait_terminal(&mgr, lead).await;
        mgr.set_project_paused(project.id, true).unwrap();
        mgr.transition_work_item(project.id, a.id, WorkAction::Accept, false).unwrap();
        if cancel {
            mgr.cancel(lead).unwrap();
        } else {
            mgr.update_work_item(project.id, b.id, WorkFields { title: "Outro escopo".into(), ..b.fields }).unwrap();
        }
        mgr.set_project_paused(project.id, false).unwrap();
        assert_eq!(mgr.get_task(lead).unwrap().turns, 1);
    }
}

#[tokio::test]
async fn coordenadora_interrompida_recupera_aviso_e_delega_uma_vez() {
    use av_core::work::{WorkAction, WorkFields, WorkKind};
    let root = tempfile::tempdir().unwrap();
    let bin = fake_claude(r#"echo '{"type":"system","subtype":"init","session_id":"sessao","model":"fake"}'
if [ -f esperar ]; then
  touch abriu
  while [ -f esperar ]; do sleep 0.02; done
fi
echo '{"type":"result","subtype":"success","result":"ok"}'"#);
    let db = root.path().join("av.db");
    let open = |store| Manager::with_limits(store, HashMap::from([(AgentKind::ClaudeCode, bin.clone())]),
        av_core::Limits { resume_interrupted: true, ..Default::default() }).unwrap();
    let mgr = open(Store::open(&db).unwrap());
    let project = mgr.add_project(root.path().to_str().unwrap(), None).unwrap();
    let new = |kind, title: &str, parent_id, dependencies| mgr.create_work_item(project.id, kind, WorkFields {
        title: title.into(), parent_id, dependencies, ..Default::default()
    }).unwrap().id;
    let feature = new(WorkKind::Feature, "Feature", None, vec![]);
    let a = new(WorkKind::Task, "A", Some(feature), vec![]);
    let b = new(WorkKind::Task, "B", Some(feature), vec![a]);
    let lead = mgr.submit_with(TaskSpec { cwd: project.path.clone(), autonomy: Autonomy::Full, ..spec() },
        av_core::SubmitOptions { work_id: Some(feature), ..Default::default() }).unwrap().0.id;
    wait_terminal(&mgr, lead).await;
    std::fs::write(root.path().join("esperar"), "").unwrap();
    let opened = || async {
        tokio::time::timeout(Duration::from_secs(5), async {
            while !root.path().join("abriu").exists() { tokio::time::sleep(Duration::from_millis(10)).await; }
        }).await.unwrap();
    };
    mgr.transition_work_item(project.id, a, WorkAction::Accept, false).unwrap();
    opened().await;
    mgr.shutdown().await;
    drop(mgr);
    std::fs::remove_file(root.path().join("abriu")).unwrap();
    let mgr = open(reopen(&db).await);
    assert_eq!(mgr.resume_interrupted(), 0);
    mgr.resume_deliveries();
    opened().await;
    let request = || av_core::Delegation { work_item: Some(b), isolated: Some(false), ..delegation("implemente") };
    let child = mgr.delegate(lead, request()).unwrap();
    assert!(mgr.delegate(lead, request()).is_err());
    mgr.resume_deliveries();
    assert_eq!(mgr.get_task(lead).unwrap().turns, 3);
    std::fs::remove_file(root.path().join("esperar")).unwrap();
    wait_terminal(&mgr, child.id).await;
    wait_terminal(&mgr, lead).await;
    assert_eq!(mgr.work_item(project.id, b).unwrap().execution_id, Some(child.id));
}

#[tokio::test]
async fn coordenadora_so_recupera_a_sessao_pedida_e_uma_unica_vez() {
    use av_core::work::{WorkAction, WorkFields, WorkKind};
    for (diagnostic, retries) in [("No conversation found with session ID: sessao", 1),
        ("No conversation found with session ID: outra", 0), ("Login expired", 0)] {
        let dir = tempfile::tempdir().unwrap();
        let mgr = manager(fake_claude(&format!(r#"echo "$*" >> argumentos
if [ -f iniciou ]; then
echo "{diagnostic}" >&2
exit 1
fi
touch iniciou
echo '{{"type":"system","subtype":"init","session_id":"sessao","model":"fake"}}'
echo '{{"type":"result","subtype":"success","result":"ok"}}'"#)));
        let project = mgr.add_project(dir.path().to_str().unwrap(), None).unwrap();
        let new = |kind, title: &str, parent_id, dependencies| mgr.create_work_item(project.id, kind, WorkFields {
            title: title.into(), parent_id, dependencies, ..Default::default()
        }).unwrap().id;
        let feature = new(WorkKind::Feature, "Feature", None, vec![]);
        let a = new(WorkKind::Task, "A", Some(feature), vec![]);
        new(WorkKind::Task, "B", Some(feature), vec![a]);
        let id = mgr.submit_with(TaskSpec { cwd: project.path.clone(), autonomy: Autonomy::Full, ..spec() },
            av_core::SubmitOptions { work_id: Some(feature), ..Default::default() }).unwrap().0.id;
        wait_terminal(&mgr, id).await;
        mgr.set_code_mode(true).unwrap();
        mgr.transition_work_item(project.id, a, WorkAction::Accept, false).unwrap();
        assert_eq!(wait_terminal(&mgr, id).await.status, TaskStatus::Failed);
        let events = mgr.events(id, None).unwrap();
        assert_eq!(events.iter().filter(|e| matches!(&e.kind, EventKind::Notice { text } if text.contains("Retomando o plano"))).count(), retries);
        assert_eq!(events.iter().filter(|e| matches!(&e.kind, EventKind::UserMessage { .. })).count(), 2);
        // Ligado depois da primeira sessão, o Code Mode só vale na que o recomeço abre.
        let opened = std::fs::read_to_string(dir.path().join("argumentos")).unwrap();
        let modes: Vec<bool> = opened.lines().filter(|l| l.contains("CODE_MODE")).map(|l| l.contains(r#"CODE_MODE":"1""#)).collect();
        assert_eq!(modes, [vec![false, false], vec![true; retries]].concat());
    }
}

/// Só uma CLI na máquina: tudo o que o usuário não escolheu nasce nela, seja qual for.
#[tokio::test]
async fn com_uma_cli_so_os_padroes_nascem_nela() {
    // As outras existem no cadastro e não no disco, para o teste não depender do PATH de quem o roda.
    let only = |agent: AgentKind| -> HashMap<AgentKind, std::path::PathBuf> {
        let cli = fake_claude("true");
        AgentKind::ALL.into_iter().map(|a| (a, if a == agent { cli.clone() } else { "/nao/existe/cli".into() })).collect()
    };
    for agent in AgentKind::ALL {
        let mgr = Manager::with_binaries(Store::in_memory().unwrap(), only(agent)).unwrap();
        assert_eq!(mgr.default_agent(), agent);
        mgr.ensure_assistant_preset(None, None).unwrap();
        for preset in mgr.presets().unwrap() {
            assert_eq!(preset.agent, agent, "{}", preset.name);
        }
        let levels = mgr.model_levels().unwrap();
        for target in [&levels.light, &levels.standard, &levels.strong] {
            assert_eq!((target.agent, target.model.is_some()), (agent, agent == AgentKind::ClaudeCode));
        }
    }

    // A CLI sumiu entre duas subidas: o preset que o usuário não ajustou passa para a que sobrou.
    let path = std::env::temp_dir().join(format!("av-rescue-{}.db", Uuid::new_v4()));
    let open = |agent| Manager::with_binaries(Store::open(&path).unwrap(), only(agent)).unwrap();
    let mgr = open(AgentKind::ClaudeCode);
    mgr.ensure_assistant_preset(None, None).unwrap();
    let reviewer = mgr.presets().unwrap().into_iter().find(|p| p.name == "Revisor").unwrap();
    let mut tuned = preset_input("Revisor");
    tuned.model = Some("opus".into());
    mgr.update_preset(reviewer.id, tuned).unwrap();
    drop(mgr);
    let mgr = open(AgentKind::Agy);
    for preset in mgr.presets().unwrap() {
        let expected = if preset.id == reviewer.id { AgentKind::ClaudeCode } else { AgentKind::Agy };
        assert_eq!(preset.agent, expected, "{}", preset.name);
    }
    drop(mgr);
    std::fs::remove_file(&path).ok();
}

/// Uma tarefa agendada para já, como o banco a guarda quando o daemon para antes da hora.
fn agendada(agent: AgentKind, created_secs_ago: i64) -> av_core::Task {
    let now = chrono::Utc::now();
    serde_json::from_value(serde_json::json!({
        "id": Uuid::new_v4(), "agent": agent, "prompt": "p", "cwd": std::env::temp_dir(), "status": "queued",
        "start_at": now + chrono::Duration::milliseconds(300), "created_at": now - chrono::Duration::seconds(created_secs_ago),
        "started_at": null, "finished_at": null, "exit_code": null, "session_id": null, "cost_usd": null, "summary": null, "retry_of": null,
    }))
    .unwrap()
}

#[tokio::test]
async fn cli_ausente_na_subida_falha_so_a_tarefa_dela() {
    let store = Store::in_memory().unwrap();
    let (sem_cli, boa) = (agendada(AgentKind::Codex, 60), agendada(AgentKind::ClaudeCode, 0));
    store.save_task(&sem_cli).unwrap();
    store.save_task(&boa).unwrap();
    let bins = HashMap::from([
        (AgentKind::Codex, PathBuf::from("/nao/existe/codex")),
        (AgentKind::ClaudeCode, fake_claude(r#"echo '{"type":"result","subtype":"success","result":"ok"}'"#)),
    ]);
    let mgr = Manager::with_binaries(store, bins).unwrap();
    assert_eq!(mgr.resume_scheduled().unwrap(), 1);
    let failed = mgr.get_task(sem_cli.id).unwrap();
    assert_eq!(failed.status, TaskStatus::Failed);
    assert!(failed.summary.unwrap().contains("não foi encontrado"));
    assert_eq!(wait_terminal(&mgr, boa.id).await.status, TaskStatus::Completed);
    mgr.delete_task(sem_cli.id).unwrap();
}

#[test]
fn interrompida_na_subida_nao_fica_com_a_espera_antiga() {
    let store = Store::in_memory().unwrap();
    let mut task = agendada(AgentKind::ClaudeCode, 0);
    task.status = TaskStatus::Running;
    task.started_at = Some(chrono::Utc::now());
    task.waiting = Some(av_core::WaitReason::Permission);
    store.save_task(&task).unwrap();
    let mgr = manager_with_store(store, PathBuf::from("claude"));
    let after = mgr.get_task(task.id).unwrap();
    assert_eq!((after.status, after.waiting), (TaskStatus::Failed, None));
}

#[tokio::test]
async fn repeticao_diaria_segue_sem_o_preset_e_com_plugin_padrao() {
    for with_preset in [true, false] {
        let mgr = manager(fake_claude(r#"echo '{"type":"result","subtype":"success","result":"ok"}'"#));
        let preset = with_preset.then(|| mgr.create_preset(preset_input("Some")).unwrap().id);
        if !with_preset {
            mgr.set_default_plugins(std::sync::Arc::new(|_| vec!["fluxo".into()]));
        }
        let at = chrono::Utc::now() + chrono::Duration::milliseconds(500);
        let task = mgr.submit(TaskSpec { start_at: Some(at), repeat_daily: true, preset_id: preset, ..spec() }).unwrap();
        if let Some(id) = preset {
            mgr.delete_preset(id).unwrap();
        }
        assert_eq!(wait_terminal(&mgr, task.id).await.status, TaskStatus::Completed);
        let next: Vec<_> = mgr.list_tasks(10, None, &all()).unwrap().into_iter().filter(|t| t.id != task.id).collect();
        assert_eq!(next.len(), 1, "a série continua (preset apagado: {with_preset})");
        assert_eq!(next[0].spec.start_at, Some(at + chrono::Duration::days(1)));
        mgr.cancel(next[0].id).unwrap();
    }
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn cancelar_no_modo_por_turno_mata_o_neto_que_ignora_o_sigterm() {
    let dir = tempfile::tempdir().unwrap();
    let pid = dir.path().join("neto");
    let mgr = manager(fake_claude(&format!(
        "(trap '' TERM; echo $$ > /dev/null; sh -c 'echo $PPID' > '{0}.tmp'; mv '{0}.tmp' '{0}'; while :; do sleep 0.2; done) &\nwait",
        pid.display()
    )));
    let task = mgr.submit(spec()).unwrap();
    let read = || std::fs::read_to_string(&pid).ok().and_then(|t| t.trim().parse::<i32>().ok());
    tokio::time::timeout(Duration::from_secs(5), async {
        while read().is_none() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();
    mgr.cancel(task.id).unwrap();
    assert_eq!(wait_terminal(&mgr, task.id).await.status, TaskStatus::Cancelled);
    let neto = read().unwrap();
    let alive = || std::fs::read_to_string(format!("/proc/{neto}/stat")).is_ok_and(|s| !s.contains(") Z "));
    // O `SIGKILL` já foi: só falta o sistema recolher o processo.
    for _ in 0..50 {
        if !alive() { return }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("o neto {neto} seguiu vivo com a tarefa já cancelada");
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn turno_acaba_com_a_cli_mesmo_com_um_filho_segurando_a_saida() {
    let dir = tempfile::tempdir().unwrap();
    let fim = dir.path().join("fim");
    let mgr = manager(fake_claude(&format!(
        "(sleep 7; echo ainda escrevo; echo vivo > '{}') &\necho '{{\"type\":\"result\",\"subtype\":\"success\",\"result\":\"ok\"}}'",
        fim.display()
    )));
    let start = std::time::Instant::now();
    let task = mgr.submit(spec()).unwrap();
    let done = wait_terminal(&mgr, task.id).await;
    assert_eq!((done.status, done.summary.as_deref()), (TaskStatus::Completed, Some("ok")));
    assert!(start.elapsed() < Duration::from_secs(5), "levou {:?}", start.elapsed());
    // No Linux, o que ficou em segundo plano continua, inclusive se ainda escreve na saída.
    tokio::time::timeout(Duration::from_secs(9), async {
        while !fim.exists() {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("o filho em segundo plano não continuou");
}

#[tokio::test]
async fn delegar_do_terminal_com_outro_modelo_nao_herda_o_esforco_do_preset() {
    let mgr = manager(fake_claude(r#"echo '{"type":"result","subtype":"success","result":"ok"}'"#));
    let dir = tempfile::tempdir().unwrap();
    let path = av_core::paths::canonicalize(dir.path()).unwrap().display().to_string();
    mgr.add_project(&path, None).unwrap();
    let preset = av_core::PresetInput { model: Some("sonnet".into()), effort: Some("high".into()), ..preset_input("Forte") };
    mgr.create_preset(preset).unwrap();
    let caller = mgr.terminal_caller("sessao-um", "kiro-cli", &path).unwrap().unwrap();
    for (model, expected) in [
        (Some("haiku"), (Some("haiku"), None)),
        (None, (Some("sonnet"), Some("high"))),
        (Some("  "), (Some("sonnet"), Some("high"))),
    ] {
        let request = av_core::Delegation {
            agent: None, preset: Some("Forte".into()), model: model.map(Into::into), isolated: Some(false), ..delegation("oi")
        };
        let spec = mgr.delegate_from_terminal(&caller, request).unwrap().spec;
        assert_eq!((spec.model.as_deref(), spec.effort.as_deref()), expected, "pedido com {model:?}");
    }
}

/// O aceite que chega da fonte externa vale o mesmo que o clique: a coordenadora parada é avisada.
#[tokio::test]
async fn aceite_pela_sincronizacao_acorda_a_coordenadora() {
    use av_core::work::{WorkFields, WorkKind, WorkStatus};
    let root = tempfile::tempdir().unwrap();
    let mgr = manager(fake_claude(r#"echo '{"type":"system","subtype":"init","session_id":"sessao","model":"fake"}'
echo '{"type":"result","subtype":"success","result":"ok"}'"#));
    let project = mgr.add_project(root.path().to_str().unwrap(), None).unwrap();
    let new = |kind, title: &str, parent_id, dependencies| mgr.create_work_item(project.id, kind, WorkFields {
        title: title.into(), parent_id, dependencies, ..Default::default()
    }).unwrap();
    let feature = new(WorkKind::Feature, "Feature", None, vec![]);
    let a = new(WorkKind::Task, "A", Some(feature.id), vec![]);
    new(WorkKind::Task, "B", Some(feature.id), vec![a.id]);
    let lead = mgr.submit_with(TaskSpec { cwd: project.path.clone(), autonomy: Autonomy::Full, ..spec() },
        av_core::SubmitOptions { work_id: Some(feature.id), ..Default::default() }).unwrap().0.id;
    assert_eq!(wait_terminal(&mgr, lead).await.turns, 1);
    let a = mgr.work_item(project.id, a.id).unwrap();
    mgr.apply_remote_work_status(project.id, a.id, a.revision, WorkStatus::Accepted).unwrap();
    assert_eq!(mgr.get_task(lead).unwrap().turns, 2, "a coordenadora não foi avisada");
    wait_terminal(&mgr, lead).await;
}

/// Um Manager com duas contas do Claude Code e uma CLI falsa que conta a pasta e o modelo com que abriu.
fn two_accounts(root: &std::path::Path) -> Manager {
    let claude = fake_claude(
        r#"cat >/dev/null
echo '{"type":"system","subtype":"init","session_id":"s1","model":"fake"}'
model=nenhum; while [ $# -gt 0 ]; do [ "$1" = "--model" ] && model=$2; shift; done
printf '{"type":"result","subtype":"success","is_error":false,"result":"%s %s"}\n' "$(basename "$(printf '%s' "$CLAUDE_CONFIG_DIR" | tr '\\' /)")" "$model""#,
    );
    let mgr = manager(claude);
    mgr.set_session_homes(av_core::sessions::Homes {
        claude: vec![root.join(".claude"), root.join(".claude-work")],
        codex: root.join("codex"), omp: root.join("omp"), agy: root.join("agy"),
    });
    mgr
}

#[tokio::test]
async fn os_padroes_do_usuario_valem_em_todo_envio_e_ficam_gravados_na_tarefa() {
    use av_core::{ChoiceSource, RunDefaults};
    let root = tempfile::tempdir().unwrap();
    let project_dir = root.path().join("proj");
    std::fs::create_dir_all(&project_dir).unwrap();
    let mgr = two_accounts(root.path());
    let project = mgr.add_project(&project_dir.display().to_string(), None).unwrap();
    let here = || TaskSpec { cwd: project.path.clone(), agent: AgentKind::ClaudeCode, model: None, ..spec() };

    // Sem padrão nenhum: a principal, com o nome gravado.
    let plain = mgr.submit(here()).unwrap();
    assert_eq!((plain.spec.account.as_deref(), plain.spec.model.as_deref()), (Some("claude"), None));

    let defaults = RunDefaults { models: [(AgentKind::ClaudeCode, "sonnet".to_owned())].into(), account: Some("claude-work".into()), agent: None };
    assert!(!mgr.run_defaults().unwrap().saved);
    assert!(mgr.set_run_defaults(RunDefaults { account: Some("outra".into()), ..Default::default() }, false).is_err());
    mgr.set_run_defaults(defaults.clone(), true).unwrap();
    // Outro app que ainda traz os antigos não passa por cima.
    assert_eq!(mgr.set_run_defaults(RunDefaults::default(), true).unwrap().defaults, defaults);

    let task = mgr.submit(here()).unwrap();
    let by = task.spec.chosen_by.unwrap();
    assert_eq!((by.account, by.model), (Some(ChoiceSource::Defaults), ChoiceSource::Defaults));
    assert_eq!(wait_terminal(&mgr, task.id).await.summary.as_deref(), Some(".claude-work sonnet"));

    // O projeto vence o padrão geral, e o pedido vence os dois; texto vazio é o padrão da CLI.
    let own = av_core::ProjectDefaults { account: Some("claude".into()), ..Default::default() };
    mgr.update_project(project.id, None, None, Some(own)).unwrap();
    let task = mgr.submit(TaskSpec { model: Some(String::new()), ..here() }).unwrap();
    assert_eq!((task.spec.account.as_deref(), task.spec.model.as_deref()), (Some("claude"), None));
    assert_eq!(task.spec.chosen_by.unwrap().account, Some(ChoiceSource::Project));
    let asked = mgr.submit(TaskSpec { account: Some("claude-work".into()), ..here() }).unwrap();
    assert_eq!(asked.spec.account.as_deref(), Some("claude-work"));

    // O reenvio repete a escolha: o padrão da CLI não vira o do usuário.
    wait_terminal(&mgr, task.id).await;
    let again = mgr.retry(task.id).unwrap();
    assert_eq!((again.spec.account.as_deref(), again.spec.model.as_deref()), (Some("claude"), None));
    assert_eq!(again.spec.chosen_by, task.spec.chosen_by);
    let unknown = av_core::ProjectDefaults { account: Some("outra".into()), ..Default::default() };
    assert!(mgr.update_project(project.id, None, None, Some(unknown)).is_err());
}

#[tokio::test]
async fn subtarefa_gasta_da_conta_de_quem_a_abriu_mesmo_com_outra_cli_no_meio() {
    let root = tempfile::tempdir().unwrap();
    let answer = r#"cat >/dev/null; echo '{"type":"result","subtype":"success","is_error":false,"result":"ok"}'"#;
    let bin = fake_claude(answer);
    let bins = HashMap::from([(AgentKind::ClaudeCode, bin.clone()), (AgentKind::Codex, bin)]);
    let mgr = Manager::with_binaries(Store::in_memory().unwrap(), bins).unwrap();
    mgr.set_session_homes(av_core::sessions::Homes {
        claude: vec![root.path().join(".claude"), root.path().join(".claude-work")],
        codex: root.path().join("codex"), omp: root.path().join("omp"), agy: root.path().join("agy"),
    });
    let top = mgr.submit(TaskSpec { account: Some("claude-work".into()), ..spec() }).unwrap();
    let request = |agent| av_core::Delegation { agent: Some(agent), isolated: Some(false), ..delegation("oi") };
    let middle = mgr.delegate(top.id, request(AgentKind::Codex)).unwrap();
    assert_eq!((middle.spec.account.as_deref(), middle.spec.chosen_by.unwrap().account), (None, None));
    let bottom = mgr.delegate(middle.id, request(AgentKind::ClaudeCode)).unwrap();
    assert_eq!(bottom.spec.account.as_deref(), Some("claude-work"));
    assert_eq!(bottom.spec.chosen_by.unwrap().account, Some(av_core::ChoiceSource::Parent));
}

#[tokio::test]
async fn conta_que_saiu_da_lista_nao_vira_a_principal() {
    let root = tempfile::tempdir().unwrap();
    let mgr = two_accounts(root.path());
    let task = mgr.submit(TaskSpec { account: Some("claude-work".into()), ..spec() }).unwrap();
    wait_terminal(&mgr, task.id).await;
    mgr.set_claude_accounts(av_core::model::ClaudeAccountsSetting { automatic: false, folders: vec![] }).unwrap();

    let error = mgr.retry(task.id).unwrap_err().to_string();
    assert!(error.contains("claude-work") && error.contains("Contas"), "{error}");
    // A mensagem na conversa que já existe também não troca de conta: o turno falha dizendo o motivo.
    mgr.send_message(task.id, "continue".into()).unwrap();
    let mut done = wait_terminal(&mgr, task.id).await;
    while done.turns < 2 { tokio::time::sleep(Duration::from_millis(20)).await; done = mgr.get_task(task.id).unwrap(); }
    let done = wait_terminal(&mgr, done.id).await;
    assert_eq!(done.status, TaskStatus::Failed);
    assert!(done.summary.unwrap().contains("claude-work"));
}

/// Issue 181: o subagente que a CLI abriu na tarefa aparece na hora, sem varredura nem projeto cadastrado, e o uso dele
/// segue contado só na tarefa.
#[tokio::test]
async fn subagente_da_cli_aparece_na_tarefa_sem_somar_o_uso_de_novo() {
    let root = tempfile::tempdir().unwrap();
    let project = root.path().join("proj");
    std::fs::create_dir_all(&project).unwrap();
    let project = av_core::paths::canonicalize(&project).unwrap();
    let homes = av_core::sessions::Homes { claude: vec![root.path().join("claude")], codex: root.path().join("codex"), omp: root.path().join("omp"), agy: root.path().join("agy") };
    let dir = homes.claude[0].join("projects/-proj");
    let subagents = dir.join("sess-181/subagents");
    std::fs::create_dir_all(&subagents).unwrap();
    let cwd = serde_json::to_string(&project).unwrap();
    let usage = r#""usage":{"input_tokens":10,"output_tokens":5}"#;
    std::fs::write(dir.join("sess-181.jsonl"), format!(
        "{{\"type\":\"user\",\"sessionId\":\"sess-181\",\"cwd\":{cwd},\"timestamp\":\"2026-12-25T10:00:00Z\",\"message\":{{\"content\":\"tarefa\"}}}}\n",
    )).unwrap();
    std::fs::write(subagents.join("agent-a1.meta.json"), r#"{"agentType":"Explore","description":"Mapear","toolUseId":"toolu_1"}"#).unwrap();
    std::fs::write(subagents.join("agent-a1.jsonl"), format!(
        "{{\"type\":\"user\",\"isSidechain\":true,\"agentId\":\"a1\",\"timestamp\":\"2026-12-25T10:00:01Z\",\"message\":{{\"role\":\"user\",\"content\":\"mapeie as rotas\"}}}}\n\
         {{\"type\":\"assistant\",\"isSidechain\":true,\"agentId\":\"a1\",\"timestamp\":\"2026-12-25T10:00:02Z\",\"message\":{{\"id\":\"m1\",\"model\":\"m\",\"role\":\"assistant\",\"stop_reason\":\"tool_use\",\"content\":[{{\"type\":\"tool_use\",\"id\":\"t\",\"name\":\"Bash\",\"input\":{{\"command\":\"ls\"}}}}],{usage}}}}}\n",
    )).unwrap();

    let claude = fake_claude(
        r#"cat >/dev/null
echo '{"type":"system","subtype":"init","session_id":"sess-181","model":"fake"}'
echo '{"type":"result","subtype":"success","is_error":false,"result":"ok"}'"#,
    );
    let mgr = Manager::with_binaries(Store::in_memory().unwrap(), HashMap::from([(AgentKind::ClaudeCode, claude)])).unwrap();
    mgr.set_session_homes(homes);
    let task = mgr.submit(TaskSpec { cwd: project.display().to_string(), ..spec() }).unwrap();
    wait_terminal(&mgr, task.id).await;

    let found = mgr.cli_subagents(task.id).unwrap();
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!((found[0].id.as_str(), found[0].call_id.as_deref()), ("a1", Some("toolu_1")));
    // O fim não foi gravado, mas o turno acabou: ninguém mais trabalha.
    assert_eq!(found[0].state, av_core::sessions::subagents::CliSubagentState::Stopped);
    let conversation = serde_json::to_string(&mgr.cli_subagent_conversation(task.id, "a1").unwrap().unwrap()).unwrap();
    assert!(conversation.contains("mapeie as rotas"), "{conversation}");
    assert!(mgr.cli_subagent_conversation(task.id, "../sess-181").unwrap().is_none());

    let comms = mgr.task_comms(task.id).unwrap();
    assert_eq!(comms.children.iter().map(|c| c.label.as_deref()).collect::<Vec<_>>(), [Some("Mapear")]);
    let tree = mgr.comms_tree(&av_core::comms::NodeRef::Task { id: task.id }).unwrap();
    assert_eq!(tree.nodes.len(), 2);

    // Com o projeto cadastrado e a varredura feita, o uso do subagente não vira sessão nem soma nada.
    mgr.add_project(&project.display().to_string(), None).unwrap();
    mgr.scan_sessions().await.unwrap();
    assert!(mgr.session_stats(None).await.unwrap().is_empty());
    assert!(mgr.active_sessions(5).unwrap().is_empty());
    assert_eq!(mgr.cli_subagents(task.id).unwrap().len(), 1);
}

/// Na fila ainda não há turno: o subagente que o cancelamento deixou pelo caminho não volta a trabalhar.
#[tokio::test]
async fn subagente_interrompido_segue_parado_com_a_tarefa_na_fila() {
    use av_core::sessions::subagents::CliSubagentState::Stopped;
    let root = tempfile::tempdir().unwrap();
    let homes = av_core::sessions::Homes { claude: vec![root.path().join("claude")], codex: root.path().join("codex"), omp: root.path().join("omp"), agy: root.path().join("agy") };
    let dir = homes.claude[0].join("projects/-proj");
    std::fs::create_dir_all(dir.join("sess-fila/subagents")).unwrap();
    std::fs::write(dir.join("sess-fila.jsonl"), "{}\n").unwrap();
    let claude = fake_claude(
        r#"cat >/dev/null
echo '{"type":"system","subtype":"init","session_id":"sess-fila","model":"fake"}'
sleep 20"#,
    );
    let limits = av_core::manager::Limits { max_running: Some(1), ..Default::default() };
    let mgr = Manager::with_limits(Store::in_memory().unwrap(), HashMap::from([(AgentKind::ClaudeCode, claude)]), limits).unwrap();
    mgr.set_session_homes(homes);
    let cwd = root.path().display().to_string();
    let task = mgr.submit(TaskSpec { cwd: cwd.clone(), ..spec() }).unwrap();
    let started = |id: Uuid| {
        let mgr = &mgr;
        async move {
            for _ in 0..200 {
                if mgr.get_task(id).unwrap().session_id.is_some() { return; }
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
            panic!("a tarefa não começou");
        }
    };
    started(task.id).await;
    // Gravou neste turno, que é cancelado no meio.
    let ts = chrono::Utc::now().to_rfc3339();
    std::fs::write(dir.join("sess-fila/subagents/agent-a1.jsonl"),
        format!("{{\"type\":\"user\",\"isSidechain\":true,\"timestamp\":\"{ts}\",\"message\":{{\"role\":\"user\",\"content\":\"vá\"}}}}\n")).unwrap();
    mgr.cancel(task.id).unwrap();
    wait_terminal(&mgr, task.id).await;
    let other = mgr.submit(TaskSpec { cwd, ..spec() }).unwrap();
    started(other.id).await;
    mgr.send_message(task.id, "continue".into()).unwrap();
    assert_eq!(mgr.get_task(task.id).unwrap().status, TaskStatus::Queued);
    assert_eq!(mgr.cli_subagents(task.id).unwrap()[0].state, Stopped);
    mgr.cancel(other.id).unwrap();
    mgr.cancel(task.id).unwrap();
}

/// O histórico não gravou o fim, mas quem o abriu esperou por ele e já teve a resposta: não fica trabalhando até o turno
/// acabar. O que gravou algo depois da resposta foi retomado, e o que só foi lançado segue trabalhando.
#[tokio::test]
async fn resposta_da_chamada_encerra_o_subagente_que_parou_sem_gravar_o_fim() {
    use av_core::sessions::subagents::CliSubagentState::{Completed, Failed, Running};
    let root = tempfile::tempdir().unwrap();
    let homes = av_core::sessions::Homes { claude: vec![root.path().join("claude")], codex: root.path().join("codex"), omp: root.path().join("omp"), agy: root.path().join("agy") };
    let dir = homes.claude[0].join("projects/-proj");
    let subagents = dir.join("sess-resp/subagents");
    std::fs::create_dir_all(&subagents).unwrap();
    std::fs::write(dir.join("sess-resp.jsonl"), "{}\n").unwrap();
    let write = |id: &str, at: chrono::DateTime<chrono::Utc>| {
        std::fs::write(subagents.join(format!("agent-{id}.meta.json")), format!("{{\"toolUseId\":\"t-{id}\"}}")).unwrap();
        std::fs::write(subagents.join(format!("agent-{id}.jsonl")),
            format!("{{\"type\":\"user\",\"isSidechain\":true,\"timestamp\":\"{}\",\"message\":{{\"role\":\"user\",\"content\":\"vá\"}}}}\n", at.to_rfc3339())).unwrap();
    };
    let claude = fake_claude(
        r#"cat >/dev/null
echo '{"type":"system","subtype":"init","session_id":"sess-resp","model":"fake"}'
for id in certo falhou retomado; do
  echo '{"type":"assistant","message":{"id":"m-'$id'","model":"fake","content":[{"type":"tool_use","id":"t-'$id'","name":"Agent","input":{}}]}}'
  erro=false; [ $id = falhou ] && erro=true
  echo '{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"t-'$id'","content":"ok","is_error":'$erro'}]}}'
done
echo '{"type":"assistant","message":{"id":"m-l","model":"fake","content":[{"type":"tool_use","id":"t-lancado","name":"Agent","input":{}}]}}'
echo '{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"t-lancado","content":"Async agent launched successfully."}]}}'
sleep 20"#,
    );
    let mgr = Manager::with_binaries(Store::in_memory().unwrap(), HashMap::from([(AgentKind::ClaudeCode, claude)])).unwrap();
    mgr.set_session_homes(homes);
    let task = mgr.submit(TaskSpec { cwd: root.path().display().to_string(), ..spec() }).unwrap();
    let answers = || mgr.events(task.id, None).unwrap().into_iter().filter(|e| matches!(e.kind, EventKind::ToolResult { .. })).map(|e| e.ts).collect::<Vec<_>>();
    for _ in 0..200 {
        if answers().len() == 4 { break; }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    let answered = answers();
    assert_eq!(answered.len(), 4);
    for id in ["certo", "falhou"] { write(id, answered[0]); }
    for id in ["retomado", "lancado"] { write(id, answered[3] + chrono::Duration::seconds(1)); }
    let mut states: Vec<_> = mgr.cli_subagents(task.id).unwrap().into_iter().map(|s| (s.id, s.state)).collect();
    states.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(states, [("certo".into(), Completed), ("falhou".into(), Failed), ("lancado".into(), Running), ("retomado".into(), Running)]);
    mgr.cancel(task.id).unwrap();
}

/// A subtarefa isolada de quem roda numa worktree parte dela: tirar a de cima com a de baixo por mesclar a deixaria sem
/// para onde ir.
#[tokio::test]
async fn worktree_nao_sai_enquanto_outra_que_parte_dela_tem_trabalho_por_mesclar() {
    let dir = git_project();
    let mgr = manager(fake_claude(
        r#"while [ ! -f liberar ]; do sleep 0.02; done
echo '{"type":"system","subtype":"init","session_id":"sessao","model":"fake"}'
echo '{"type":"result","subtype":"success","result":"ok"}'"#,
    ));
    let lead = mgr
        .submit(TaskSpec { cwd: dir.display().to_string(), autonomy: Autonomy::Full, isolated: true, ..spec() })
        .unwrap();
    running(&mgr, lead.id).await;
    let lead = mgr.get_task(lead.id).unwrap();
    let lead_dir = PathBuf::from(&lead.worktree.as_ref().unwrap().dir);

    let child = mgr.delegate(lead.id, av_core::Delegation { isolated: Some(true), ..delegation("escreva") }).unwrap();
    running(&mgr, child.id).await;
    let child_dir = PathBuf::from(&mgr.get_task(child.id).unwrap().worktree.unwrap().dir);
    std::fs::write(child_dir.join("filha.txt"), "trabalho da filha\n").unwrap();
    std::fs::write(child_dir.join("liberar"), "").unwrap();
    wait_terminal(&mgr, child.id).await;
    // Só o arquivo que soltou a CLI falsa: o da mãe tem o mesmo nome.
    std::fs::remove_file(child_dir.join("liberar")).unwrap();

    std::fs::write(lead_dir.join("mae.txt"), "trabalho da mãe\n").unwrap();
    std::fs::write(lead_dir.join("liberar"), "").unwrap();
    wait_terminal(&mgr, lead.id).await;

    for refused in [mgr.merge_worktree(lead.id).await, mgr.discard_worktree(lead.id).await] {
        let why = refused.expect_err("a subtarefa ainda não foi mesclada").to_string();
        assert!(why.contains(&child.id.simple().to_string()[..8]), "{why}");
    }
    // Resolvida a de baixo, a de cima sai.
    mgr.merge_worktree(child.id).await.unwrap();
    mgr.merge_worktree(lead.id).await.unwrap();
    assert_eq!(std::fs::read_to_string(dir.join("filha.txt")).unwrap(), "trabalho da filha\n");
    cleanup(dir);
}

/// A subtarefa que não mudou nada não prende a de cima, mesmo quando esta reescreve o commit de onde a outra partiu.
#[tokio::test]
async fn subtarefa_sem_mudanca_nao_segura_a_worktree_de_cima() {
    let dir = git_project();
    let mgr = manager(fake_claude(
        r#"while [ ! -f liberar ]; do sleep 0.02; done
echo '{"type":"system","subtype":"init","session_id":"sessao","model":"fake"}'
echo '{"type":"result","subtype":"success","result":"ok"}'"#,
    ));
    let lead = mgr
        .submit(TaskSpec { cwd: dir.display().to_string(), autonomy: Autonomy::Full, isolated: true, ..spec() })
        .unwrap();
    running(&mgr, lead.id).await;
    let lead_dir = PathBuf::from(&mgr.get_task(lead.id).unwrap().worktree.unwrap().dir);
    let commit = |args: &[&str]| {
        let identity = ["-c", "user.name=Teste", "-c", "user.email=teste@example.com"];
        let done = std::process::Command::new("git").arg("-C").arg(&lead_dir).args(identity).args(args).status().unwrap();
        assert!(done.success(), "{args:?}");
    };
    std::fs::write(lead_dir.join("mae.txt"), "um\n").unwrap();
    commit(&["add", "mae.txt"]);
    commit(&["commit", "-q", "-m", "primeiro"]);

    let child = mgr.delegate(lead.id, av_core::Delegation { isolated: Some(true), ..delegation("leia") }).unwrap();
    running(&mgr, child.id).await;
    let child_dir = PathBuf::from(&mgr.get_task(child.id).unwrap().worktree.unwrap().dir);
    std::fs::write(child_dir.join("liberar"), "").unwrap();
    wait_terminal(&mgr, child.id).await;
    std::fs::remove_file(child_dir.join("liberar")).unwrap();

    std::fs::write(lead_dir.join("mae.txt"), "um\ndois\n").unwrap();
    commit(&["commit", "-q", "-a", "--amend", "-m", "reescrito"]);
    std::fs::write(lead_dir.join("liberar"), "").unwrap();
    wait_terminal(&mgr, lead.id).await;

    mgr.merge_worktree(lead.id).await.unwrap();
    assert_eq!(std::fs::read_to_string(dir.join("mae.txt")).unwrap(), "um\ndois\n");
    // A que sobrou, sem nada próprio, ainda se descarta.
    mgr.discard_worktree(child.id).await.unwrap();
    assert!(!child_dir.exists());
    cleanup(dir);
}
