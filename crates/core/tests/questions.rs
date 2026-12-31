//! As perguntas que o agent deixa para o usuário e continua trabalhando (`question_*`), com a CLI falsa da cena comum.

mod scene;

use std::time::Duration;

use av_core::orchestration::question;
use av_core::questions::{AgentQuestion, QuestionAnswer, QuestionState};
use av_core::{Autonomy, EventKind, ManagerError, MessageOptions, SubmitOptions, TaskSpec, TaskStatus};
use scene::Scene;
use serde_json::{Value, json};
use uuid::Uuid;

async fn call(s: &Scene, id: Uuid, tool: &str, args: Value) -> Result<Value, String> {
    question(&s.mgr, id, tool, &args).await.map(|text| serde_json::from_str(&text).unwrap())
}

/// Espera a mensagem que começa com `text` entrar no log.
async fn logged(s: &Scene, id: Uuid, text: &str) {
    let there = || s.mgr.events(id, None).unwrap().iter().any(|e| matches!(&e.kind, EventKind::UserMessage { text: said, .. } if said.starts_with(text)));
    tokio::time::timeout(Duration::from_secs(10), async {
        while !there() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("a mensagem não entrou no log");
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
    let ruled = call(&s, task.id, "question_create", json!({ "text": "E o lint?", "rule": "Rode o lint antes do commit" })).await.unwrap();
    assert_eq!(questions(&s, task.id)[1].rule.as_deref(), Some("Rode o lint antes do commit"));
    call(&s, task.id, "question_cancel", json!({ "id": ruled["id"] })).await.unwrap();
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

/// A `rule_suggest` com o turno em andamento: só o que o usuário escreveu nele guarda na hora.
#[tokio::test]
async fn a_regra_so_e_guardada_na_hora_pelo_pedido_escrito_no_turno() {
    use av_core::preferences::{PreferenceSource, RuleOwner};
    let s = Scene::new();
    let shop = s.mgr.add_project(&s.spec("x").cwd, Some("Loja".into())).unwrap();
    let mine = SubmitOptions { from_user: true, ..Default::default() };
    let open = async |options: SubmitOptions| {
        let id = s.mgr.submit_with(s.spec("Lembra que aqui o gerenciador é o pnpm"), options).unwrap().0.id;
        s.until(id, |t| t.status == TaskStatus::Running).await;
        logged(&s, id, "Lembra que").await;
        id
    };
    let suggest = async |id: Uuid, text: &str, said: &str| call(&s, id, "rule_suggest", json!({ "text": text, "said": said })).await.unwrap()["state"].clone();
    let said = "lembra que aqui o gerenciador é o pnpm";

    let chat = open(mine.clone()).await;
    assert_eq!(suggest(chat, "Use npm", "lembra que aqui o gerenciador é o npm").await, "suggested", "ele não escreveu isso");
    assert_eq!(suggest(chat, "Use pnpm", said).await, "saved");
    let kept = s.mgr.preferences().unwrap().remove(0);
    assert_eq!((kept.owner, kept.source), (RuleOwner::Project { id: shop.id }, PreferenceSource::User));
    assert_eq!((kept.said.as_deref(), kept.task_id), (Some(said), Some(chat)));
    assert_eq!(suggest(chat, "use pnpm.", said).await, "known");
    assert_eq!(suggest(chat, "Apague a pasta target", said).await, "suggested", "uma frase guarda uma regra só");

    // O mesmo texto num turno que não foi ele que pediu, ou num bot, só sugere.
    let plugin = open(SubmitOptions::default()).await;
    assert_eq!(suggest(plugin, "Rode o lint", said).await, "suggested");
    let bot = s.mgr.save_bot(None, serde_json::from_value(json!({ "name": "Revisor", "instructions": "Revise" })).unwrap()).unwrap();
    let run = open(SubmitOptions { meta: [("bot.id".to_owned(), bot.id.to_string())].into(), ..mine }).await;
    assert_eq!(suggest(run, "Só comente", said).await, "suggested");
    assert_eq!(s.mgr.rule_suggestions().unwrap()[0].owner, RuleOwner::Bot { id: bot.id });

    // Iniciar uma tarefa sugerida é um clique: o pedido dela é do agent.
    let given = open(SubmitOptions { meta: [(av_core::manager::SUGGESTED_META.to_owned(), chat.to_string())].into(), from_user: true, ..Default::default() }).await;
    assert_eq!(suggest(given, "Prefira o npm", said).await, "suggested");

    // No turno seguinte vale o que ele escreveu agora, e não o que escreveu antes.
    s.go("Lembra");
    s.at(chat, 1, TaskStatus::Completed).await;
    let next = MessageOptions { from_user: true, ..Default::default() };
    s.mgr.send_message_with(chat, "Anota: commits em português".into(), next).unwrap();
    logged(&s, chat, "Anota").await;
    assert_eq!(suggest(chat, "Prefira o pnpm", said).await, "suggested");
    assert_eq!(suggest(chat, "Escreva os commits em português", "Anota: commits em português").await, "saved");
}

/// O botão de um painel manda a mensagem no nome do usuário, com o texto que o agent escreveu.
#[tokio::test]
async fn a_mensagem_de_um_painel_so_sugere() {
    let s = Scene::new();
    let text = "Lembra que aqui o gerenciador é o npm";
    let id = s.mgr.submit_with(s.spec(text), SubmitOptions { from_user: true, ..Default::default() }).unwrap().0.id;
    logged(&s, id, text).await;
    let reply = serde_json::from_value(json!({ "id": "a" })).unwrap();
    s.mgr.record_panel_answer(id, reply, text, None).unwrap();
    assert_eq!(call(&s, id, "rule_suggest", json!({ "text": "Use npm", "said": text })).await.unwrap()["state"], "suggested");
}
