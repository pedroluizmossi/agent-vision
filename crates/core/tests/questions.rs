//! As perguntas que o agent deixa para o usuário e continua trabalhando (`question_*`), com a CLI falsa da cena comum.

mod scene;

use std::time::Duration;

use av_core::orchestration::question;
use av_core::questions::{AgentQuestion, QuestionAnswer, QuestionState};
use av_core::{Autonomy, ManagerError, MessageOptions, TaskSpec, TaskStatus};
use scene::Scene;
use serde_json::{Value, json};
use uuid::Uuid;

async fn call(s: &Scene, id: Uuid, tool: &str, args: Value) -> Result<Value, String> {
    question(&s.mgr, id, tool, &args).await.map(|text| serde_json::from_str(&text).unwrap())
}

fn letter(option: &str) -> QuestionAnswer {
    QuestionAnswer { option: Some(option.into()), text: None }
}

fn questions(s: &Scene, id: Uuid) -> Vec<AgentQuestion> {
    s.mgr.get_task(id).unwrap().questions
}

fn port() -> Value {
    json!({ "text": "Qual porta?", "options": ["8080", "9090"], "recommended": "B", "reason": "está livre", "context": "A API antiga usa 8080." })
}

#[tokio::test]
async fn o_agent_pergunta_segue_e_a_resposta_chega_na_fila_do_turno() {
    let s = Scene::new();
    let task = s.submit("pai").await;
    s.until(task.id, |t| t.status == TaskStatus::Running).await;
    let made = call(&s, task.id, "question_create", port()).await.unwrap();
    assert_eq!((made["id"].as_u64(), made["state"].as_str(), made["recommended"].as_str()), (Some(1), Some("open"), Some("B")));
    // A mesma pergunta aberta não se repete.
    assert_eq!(call(&s, task.id, "question_create", port()).await.unwrap()["id"], 1);
    assert_eq!(questions(&s, task.id).len(), 1);
    // Rodando, a tarefa não está perguntando: ela segue.
    assert!(!s.mgr.get_task(task.id).unwrap().asking);

    let after = s.mgr.answer_question(task.id, 1, &letter("a")).unwrap();
    assert_eq!(after.queue.len(), 1);
    assert!(after.queue[0].text.contains("#1") && after.queue[0].text.ends_with("A) 8080"), "{}", after.queue[0].text);
    assert!(matches!(s.mgr.answer_question(task.id, 1, &letter("B")), Err(ManagerError::Conflict(_))), "só uma resposta");

    s.go("pai");
    s.go("Resposta");
    let done = s.until(task.id, |t| t.turns == 2 && t.status.is_settled()).await;
    assert!(!done.asking && done.queue.is_empty());
    assert_eq!((done.questions[0].state, done.questions[0].answer.as_deref()), (QuestionState::Answered, Some("A) 8080")));
}

#[tokio::test]
async fn turno_que_acaba_com_pergunta_aberta_espera_e_segura_a_encadeada() {
    let s = Scene::new();
    let first = s.submit("pai").await;
    let next = s.mgr.submit(TaskSpec { after: Some(first.id), ..s.spec("b") }).unwrap();
    s.until(first.id, |t| t.status == TaskStatus::Running).await;
    call(&s, first.id, "question_create", port()).await.unwrap();
    s.go("pai");
    let ended = s.until(first.id, |t| t.status == TaskStatus::Completed).await;
    assert_eq!((ended.asking, ended.asked()), (true, Some("Qual porta?")));
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert_eq!(s.mgr.get_task(next.id).unwrap().status, TaskStatus::Queued);

    // Parada, a resposta abre o turno na hora; nada fica na fila.
    s.go("Resposta");
    s.go("b");
    let text = QuestionAnswer { option: None, text: Some("use a 7000".into()) };
    assert!(s.mgr.answer_question(first.id, 1, &text).unwrap().queue.is_empty());
    s.until(next.id, |t| t.status == TaskStatus::Completed).await;
    assert!(!s.mgr.get_task(first.id).unwrap().asking);
    assert!(s.prompts().contains("Resposta à pergunta #1 (\"Qual porta?\"): use a 7000"));
}

#[tokio::test]
async fn resposta_lida_pela_ferramenta_nao_chega_de_novo_como_mensagem() {
    let s = Scene::new();
    let task = s.submit("pai").await;
    s.until(task.id, |t| t.status == TaskStatus::Running).await;
    assert_eq!(call(&s, task.id, "question_wait", json!({})).await.unwrap()["outcome"], "no_open");
    call(&s, task.id, "question_create", port()).await.unwrap();
    assert_eq!(call(&s, task.id, "question_wait", json!({ "id": 1, "timeout_secs": 0.1 })).await.unwrap()["outcome"], "still_open");

    let (waited, _) = tokio::join!(call(&s, task.id, "question_wait", json!({ "timeout_secs": 10 })), async {
        tokio::time::sleep(Duration::from_millis(150)).await;
        s.mgr.answer_question(task.id, 1, &letter("B")).unwrap();
    });
    let waited = waited.unwrap();
    assert_eq!((waited["outcome"].as_str(), waited["questions"][0]["answer"].as_str()), (Some("answered"), Some("B) 9090")));
    assert_eq!(waited["questions"][0]["followed_recommendation"], true);
    assert!(s.mgr.get_task(task.id).unwrap().queue.is_empty(), "já foi lida");
    // Perguntar pelo número de uma já lida devolve a resposta, sem esperar.
    assert_eq!(call(&s, task.id, "question_wait", json!({ "id": "#1" })).await.unwrap()["outcome"], "answered");

    s.go("pai");
    let done = s.until(task.id, |t| t.status.is_settled()).await;
    assert_eq!((done.turns, done.asking), (1, false));
}

#[tokio::test]
async fn resposta_com_anexo_fica_na_fila_mesmo_depois_de_lida() {
    let s = Scene::new();
    let task = s.submit("pai").await;
    s.until(task.id, |t| t.status == TaskStatus::Running).await;
    call(&s, task.id, "question_create", port()).await.unwrap();
    let log = s.mgr.save_attachment(task.id, Some("erro.log"), "", b"falhou").unwrap();
    let options = |autonomy| MessageOptions { attachments: vec![log.clone()], autonomy, ..Default::default() };
    // Com o agent rodando não há como trocar a autonomia: recusa, e a pergunta segue aberta.
    let refused = s.mgr.answer_question_with(task.id, 1, &QuestionAnswer::default(), options(Some(Autonomy::ReadOnly)));
    assert!(matches!(refused, Err(ManagerError::Busy(_))));
    assert!(questions(&s, task.id)[0].is_open());

    s.mgr.answer_question_with(task.id, 1, &QuestionAnswer::default(), options(None)).unwrap();
    assert_eq!(call(&s, task.id, "question_wait", json!({ "id": 1 })).await.unwrap()["outcome"], "answered");
    let queue = s.mgr.get_task(task.id).unwrap().queue;
    assert_eq!((queue.len(), queue[0].attachments.len()), (1, 1), "a ferramenta não entrega o anexo");
    s.go("Resposta");
    s.go("pai");
}

/// Com ou sem anexo: na fila, a resposta ainda não chegou ao agent.
#[tokio::test]
async fn resposta_tirada_da_fila_reabre_a_pergunta() {
    let s = Scene::new();
    let task = s.submit("pai").await;
    s.until(task.id, |t| t.status == TaskStatus::Running).await;
    call(&s, task.id, "question_create", port()).await.unwrap();
    let log = s.mgr.save_attachment(task.id, Some("erro.log"), "", b"falhou").unwrap();
    for attachments in [Vec::new(), vec![log]] {
        let options = MessageOptions { attachments, ..Default::default() };
        let item = s.mgr.answer_question_with(task.id, 1, &letter("A"), options).unwrap().queue[0].id;
        let after = s.mgr.unqueue_message(task.id, item).unwrap();
        assert!(after.queue.is_empty() && after.questions[0].is_open() && after.questions[0].answer.is_none(), "{:?}", after.questions);
        let status = call(&s, task.id, "question_status", json!({ "id": 1 })).await.unwrap();
        assert_eq!((status["questions"][0]["state"].as_str(), &status["questions"][0]["answer"]), (Some("open"), &Value::Null));
    }
    s.go("pai");
}

/// O resultado dos comandos do usuário (ADR 0068) vai com a resposta: ler a pergunta pela ferramenta não o tira da fila.
#[tokio::test]
async fn resposta_com_nota_do_daemon_fica_na_fila_mesmo_depois_de_lida() {
    let s = Scene::new();
    let task = s.submit("pai").await;
    s.until(task.id, |t| t.status == TaskStatus::Running).await;
    call(&s, task.id, "question_create", port()).await.unwrap();
    let options = MessageOptions { note: Some("<nota>".into()), ..Default::default() };
    s.mgr.answer_question_with(task.id, 1, &letter("A"), options).unwrap();
    call(&s, task.id, "question_wait", json!({ "id": 1 })).await.unwrap();
    let queue = s.mgr.get_task(task.id).unwrap().queue;
    assert!(queue.len() == 1 && queue[0].text.starts_with("Resposta à pergunta #1") && queue[0].text.ends_with("\n\n<nota>"), "{queue:?}");
    // Tirar o resto da fila não desfaz o que o agent já leu.
    let after = s.mgr.unqueue_message(task.id, queue[0].id).unwrap();
    assert_eq!((after.questions[0].is_open(), after.questions[0].answer.is_some()), (false, true), "{:?}", after.questions);
    s.go("Resposta");
    s.go("pai");
}

#[tokio::test]
async fn recomendar_cancelar_e_os_limites() {
    let s = Scene::new();
    let task = s.submit("pai").await;
    s.until(task.id, |t| t.status == TaskStatus::Running).await;
    call(&s, task.id, "question_create", port()).await.unwrap();
    let changed = call(&s, task.id, "question_recommend", json!({ "id": 1, "option": "A", "reason": "mudou" })).await.unwrap();
    assert_eq!(changed["recommended"], "A");
    assert!(call(&s, task.id, "question_recommend", json!({ "id": 1, "option": "Z" })).await.is_err());
    for n in 2..=5 {
        call(&s, task.id, "question_create", json!({ "text": format!("Pergunta {n}?") })).await.unwrap();
    }
    let full = call(&s, task.id, "question_create", json!({ "text": "Mais uma?" })).await.unwrap_err();
    assert!(full.contains("#1") && full.contains("#5"), "{full}");
    assert_eq!(call(&s, task.id, "question_cancel", json!({ "id": 1, "reason": "achei no código" })).await.unwrap()["state"], "cancelled");
    assert!(s.mgr.answer_question(task.id, 1, &letter("A")).is_err());
    call(&s, task.id, "question_create", json!({ "text": "Mais uma?" })).await.unwrap();
    let status = call(&s, task.id, "question_status", json!({})).await.unwrap();
    assert_eq!(status["questions"].as_array().unwrap().len(), 6);
    assert_eq!(status["questions"][5]["id"], 6, "o número não se repete");
    for bad in [json!({ "id": 99 }), json!({ "id": 1.5 }), json!({ "id": "x" }), json!({})] {
        assert!(call(&s, task.id, "question_cancel", bad).await.is_err());
    }
    s.go("pai");
}

#[tokio::test]
async fn subtarefa_nao_pergunta_ao_usuario() {
    let s = Scene::new();
    let parent = s.submit("pai").await;
    let child = s.delegate(parent.id, "a");
    assert!(call(&s, child, "question_create", port()).await.is_err());
    s.go("a");
    s.go("pai");
}

#[tokio::test]
async fn wait_sai_na_hora_quando_a_tarefa_e_cancelada() {
    let s = Scene::new();
    let task = s.submit("pai").await;
    s.until(task.id, |t| t.status == TaskStatus::Running).await;
    call(&s, task.id, "question_create", port()).await.unwrap();
    let started = std::time::Instant::now();
    let (waited, _) = tokio::join!(call(&s, task.id, "question_wait", json!({ "timeout_secs": 30 })), async {
        tokio::time::sleep(Duration::from_millis(100)).await;
        s.mgr.cancel(task.id).unwrap();
    });
    assert_eq!(waited.unwrap()["outcome"], "still_open");
    assert!(started.elapsed() < Duration::from_secs(5), "question_wait não saiu ao cancelar: {:?}", started.elapsed());
}

#[tokio::test]
async fn cancelar_a_ultima_pergunta_aberta_em_tarefa_parada_limpa_asking() {
    let s = Scene::new();
    let task = s.submit("pai").await;
    s.until(task.id, |t| t.status == TaskStatus::Running).await;
    call(&s, task.id, "question_create", port()).await.unwrap();
    s.go("pai");
    let ended = s.until(task.id, |t| t.status == TaskStatus::Completed).await;
    assert!(ended.asking);
    call(&s, task.id, "question_cancel", json!({ "id": 1, "reason": "não precisa mais" })).await.unwrap();
    assert!(!s.mgr.get_task(task.id).unwrap().asking, "asking continuou preso depois de cancelar a última pergunta");
}

#[tokio::test]
async fn ignorar_com_o_agent_trabalhando_fecha_so_aquela_e_avisa_dentro_do_turno() {
    let s = Scene::new();
    let task = s.submit("pai").await;
    s.until(task.id, |t| t.status == TaskStatus::Running).await;
    for n in 1..=5 {
        call(&s, task.id, "question_create", json!({ "text": format!("Pergunta {n}?") })).await.unwrap();
    }
    let after = s.mgr.ignore_question(task.id, 2).unwrap();
    assert_eq!(after.questions.iter().filter(|q| q.is_open()).map(|q| q.number).collect::<Vec<_>>(), [1, 3, 4, 5]);
    assert_eq!((after.questions[1].state, after.questions[1].answer.as_deref()), (QuestionState::Ignored, None));
    assert!(after.queue.len() == 1 && after.queue[0].enter_turn && after.queue[0].text.starts_with("[agent-vision] O usuário ignorou a pergunta #2: Pergunta 2?"), "{:?}", after.queue);
    // Fechada de vez: nem de novo, nem com uma resposta ou uma desistência por cima.
    assert!(matches!(s.mgr.ignore_question(task.id, 2), Err(ManagerError::Conflict(_))));
    assert!(s.mgr.answer_question(task.id, 2, &QuestionAnswer { option: None, text: Some("sim".into()) }).is_err());
    assert!(call(&s, task.id, "question_cancel", json!({ "id": 2 })).await.is_err());
    // Ela deixou de contar no limite.
    call(&s, task.id, "question_create", json!({ "text": "Mais uma?" })).await.unwrap();
    // O agent que consulta já sabe: o aviso sai da fila.
    let status = call(&s, task.id, "question_status", json!({ "id": 2 })).await.unwrap();
    assert_eq!((status["questions"][0]["state"].as_str(), &status["questions"][0]["answer"]), (Some("ignored"), &Value::Null));
    assert!(status["questions"][0]["note"].as_str().unwrap().contains("ignorou"));
    assert!(s.mgr.get_task(task.id).unwrap().queue.is_empty());
    s.go("pai");
}

#[tokio::test]
async fn ignorar_solta_o_wait_na_hora() {
    let s = Scene::new();
    let task = s.submit("pai").await;
    s.until(task.id, |t| t.status == TaskStatus::Running).await;
    call(&s, task.id, "question_create", port()).await.unwrap();
    let started = std::time::Instant::now();
    let (waited, _) = tokio::join!(call(&s, task.id, "question_wait", json!({ "timeout_secs": 30 })), async {
        tokio::time::sleep(Duration::from_millis(100)).await;
        s.mgr.ignore_question(task.id, 1).unwrap();
    });
    let waited = waited.unwrap();
    assert_eq!((waited["outcome"].as_str(), waited["questions"][0]["state"].as_str()), (Some("ignored"), Some("ignored")));
    assert!(started.elapsed() < Duration::from_secs(5), "question_wait não saiu ao ignorar: {:?}", started.elapsed());
    s.go("pai");
}

/// O aviso que ninguém leu não vira um turno depois de o agent parar, nem troca o resultado dele.
#[tokio::test]
async fn o_aviso_nao_lido_some_com_o_fim_do_turno() {
    let s = Scene::new();
    let task = s.submit("pai").await;
    s.until(task.id, |t| t.status == TaskStatus::Running).await;
    call(&s, task.id, "question_create", port()).await.unwrap();
    s.mgr.ignore_question(task.id, 1).unwrap();
    s.go("pai");
    let done = s.until(task.id, |t| t.status.is_settled() && t.queue.is_empty()).await;
    s.quiet().await;
    let now = s.mgr.get_task(task.id).unwrap();
    assert_eq!((done.asking, now.turns, now.summary.as_deref()), (false, 1, Some("feito: pai")));
    assert!(!s.prompts().contains("ignorou"));
}

#[tokio::test]
async fn ignorar_a_ultima_com_a_tarefa_parada_solta_a_encadeada_sem_abrir_turno() {
    let s = Scene::new();
    let first = s.submit("pai").await;
    let next = s.mgr.submit(TaskSpec { after: Some(first.id), ..s.spec("b") }).unwrap();
    s.until(first.id, |t| t.status == TaskStatus::Running).await;
    call(&s, first.id, "question_create", port()).await.unwrap();
    call(&s, first.id, "question_create", json!({ "text": "E o nome?" })).await.unwrap();
    s.go("pai");
    s.go("b");
    assert!(s.until(first.id, |t| t.status == TaskStatus::Completed).await.asking);
    assert!(s.mgr.ignore_question(first.id, 1).unwrap().asking, "a outra ainda espera");
    s.quiet().await;
    assert_eq!(s.mgr.get_task(next.id).unwrap().status, TaskStatus::Queued);
    let after = s.mgr.ignore_question(first.id, 2).unwrap();
    assert!(!after.asking && after.queue.is_empty());
    s.until(next.id, |t| t.status == TaskStatus::Completed).await;
    assert_eq!(s.mgr.get_task(first.id).unwrap().turns, 1);
}

#[tokio::test]
async fn ignorar_a_ultima_abre_a_revisao_automatica_que_ela_segurava() {
    let s = Scene::new();
    s.git();
    let input = serde_json::from_value(json!({ "name": "Revisor da ignorada", "agent": "claude_code", "autonomy": "read_only" }));
    let reviewer = s.mgr.create_preset(input.unwrap()).unwrap();
    let task = s.submit_spec(TaskSpec { isolated: true, review_with: Some(reviewer.id), ..s.spec("pai") }).await;
    s.until(task.id, |t| t.status == TaskStatus::Running).await;
    call(&s, task.id, "question_create", port()).await.unwrap();
    s.go("pai");
    s.go("Revise");
    s.until(task.id, |t| t.status == TaskStatus::Review && t.asking).await;
    s.quiet().await;
    assert!(s.mgr.children(task.id).unwrap().is_empty());
    s.mgr.ignore_question(task.id, 1).unwrap();
    assert_eq!(s.mgr.children(task.id).unwrap().len(), 1, "a revisão não abriu");
}

#[tokio::test]
async fn ignorar_a_ultima_poe_o_item_planejado_para_andar() {
    use av_core::work::{WorkFields, WorkKind, WorkStatus};
    let s = Scene::new();
    let cwd = s.dir.path().join("cwd").canonicalize().unwrap().display().to_string();
    let project = s.mgr.add_project(&cwd, None).unwrap();
    let fields = WorkFields { title: "Entrega".into(), criteria: vec!["passou".into()], ..Default::default() };
    let item = s.mgr.create_work_item(project.id, WorkKind::Task, fields).unwrap();
    let options = av_core::SubmitOptions { work_id: Some(item.id), ..Default::default() };
    let (task, _) = s.mgr.submit_with(s.spec("pai"), options).unwrap();
    s.until(task.id, |t| t.status == TaskStatus::Running).await;
    call(&s, task.id, "question_create", port()).await.unwrap();
    s.go("pai");
    s.until(task.id, |t| t.status == TaskStatus::Completed).await;
    assert_eq!(s.mgr.work_item(project.id, item.id).unwrap().status, WorkStatus::Waiting);
    s.mgr.ignore_question(task.id, 1).unwrap();
    let item = s.mgr.work_item(project.id, item.id).unwrap();
    assert_eq!((item.status, item.note), (WorkStatus::InProgress, None));
}

/// A resposta final que só repete a pergunta registrada não a traz de volta.
#[tokio::test]
async fn ignorar_vale_tambem_para_a_repetida_no_fim_do_turno() {
    let s = Scene::new();
    s.mark("pergunta-pai");
    for before in [true, false] {
        let task = s.submit("pai").await;
        s.until(task.id, |t| t.status == TaskStatus::Running).await;
        call(&s, task.id, "question_create", json!({ "text": "Qual porta usar em pai?" })).await.unwrap();
        if before {
            s.mgr.ignore_question(task.id, 1).unwrap();
        }
        s.go("pai");
        let ended = s.until(task.id, |t| t.status == TaskStatus::Completed).await;
        assert_eq!(ended.asking, !before);
        if !before {
            assert!(!s.mgr.ignore_question(task.id, 1).unwrap().asking);
        }
        s.unmark("go-pai");
    }
}

#[tokio::test]
async fn a_ignorada_continua_ignorada_depois_de_reabrir_o_banco() {
    let s = Scene::new();
    let task = s.submit("pai").await;
    s.until(task.id, |t| t.status == TaskStatus::Running).await;
    call(&s, task.id, "question_create", port()).await.unwrap();
    s.go("pai");
    s.until(task.id, |t| t.status == TaskStatus::Completed && t.asking).await;
    s.mgr.ignore_question(task.id, 1).unwrap();
    let Scene { dir, mgr } = s;
    mgr.shutdown().await;
    drop(mgr);
    let again = Scene::reopen(&dir, Default::default()).await.get_task(task.id).unwrap();
    assert_eq!((again.questions[0].state, again.asking), (QuestionState::Ignored, false));
}
