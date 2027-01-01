//! As preferências do usuário (ADR 0108): entram em toda tarefa nova, uma vez só, e o reenvio leva as de agora.
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use av_core::assistant::{ActionState, META_ROLE, ROLE_CONVERSATION};
use av_core::preferences::{MAX_ITEMS, PreferenceSource};
use av_core::{AgentKind, BusMessage, Limits, Manager, ManagerError, Store, SubmitOptions, Task, TaskSpec};
use serde_json::{Value, json};
use uuid::Uuid;

fn folder() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("av-preferences-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    av_core::paths::canonicalize(&dir).unwrap()
}

fn manager() -> Manager {
    let claude = av_fake_cli::sh(
        &folder().join("claude"),
        r#"echo '{"type":"system","subtype":"init","session_id":"sessao","model":"fake"}'
echo '{"type":"result","subtype":"error_during_execution","is_error":true,"result":"caiu"}'
exit 1"#,
    );
    Manager::with_limits(Store::in_memory().unwrap(), HashMap::from([(AgentKind::ClaudeCode, claude)]), Limits::default()).unwrap()
}

fn spec(cwd: &Path) -> TaskSpec {
    serde_json::from_value(json!({ "agent": "claude_code", "prompt": "oi", "cwd": cwd })).unwrap()
}

async fn settled(mgr: &Manager, id: Uuid) -> Task {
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

fn instructions(mgr: &Manager, spec: TaskSpec) -> String {
    mgr.prepare_spec_for_tests(spec).unwrap().instructions.unwrap_or_default()
}

#[tokio::test]
async fn entram_em_toda_tarefa_nova_depois_do_projeto_e_o_reenvio_leva_as_de_agora() {
    let mgr = manager();
    let dir = folder();
    let project = mgr.add_project(dir.to_str().unwrap(), Some("Loja".into())).unwrap();
    mgr.update_project(project.id, None, Some("Use pnpm.".into()), None).unwrap();
    assert_eq!(instructions(&mgr, spec(&dir)), "Instruções do projeto Loja:\nUse pnpm.", "sem preferência, nada muda");

    let old = mgr.add_preference("PR sempre com imagens", PreferenceSource::User).unwrap();
    let own = TaskSpec { instructions: Some("Você é revisor.".into()), ..spec(&dir) };
    let task = settled(&mgr, mgr.submit(own).unwrap().id).await;
    let first = task.spec.instructions.clone().unwrap();
    let at = |text: &str| first.find(text).unwrap_or_else(|| panic!("falta {text}: {first}"));
    assert!(at("Você é revisor.") < at("Use pnpm.") && at("Use pnpm.") < at("- PR sempre com imagens"));

    // Mudou a lista: a tarefa que existe fica como estava, e o reenvio troca o bloco em vez de juntar outro.
    mgr.edit_preference(old.id, "PR com imagens de antes e depois", None).unwrap();
    assert_eq!(mgr.get_task(task.id).unwrap().spec.instructions.as_deref(), Some(first.as_str()));
    let again = settled(&mgr, mgr.retry(task.id).unwrap().id).await.spec.instructions.unwrap();
    assert!(again.contains("- PR com imagens de antes e depois") && !again.contains("PR sempre com imagens"), "{again}");
    assert_eq!((again.matches("av:preferences").count(), again.matches("Você é revisor.").count()), (2, 1), "{again}");

    // Sem nenhuma, o reenvio sai limpo.
    mgr.remove_preference(old.id, None).unwrap();
    let clean = settled(&mgr, mgr.retry(task.id).unwrap().id).await.spec.instructions.unwrap();
    assert_eq!(clean, "Você é revisor.\n\nInstruções do projeto Loja:\nUse pnpm.");
}

#[test]
fn a_lista_e_curta_sem_repetidas_e_avisa_quem_esta_olhando() {
    let mgr = manager();
    let mut bus = mgr.subscribe();
    let first = mgr.add_preference("Responda em português", PreferenceSource::User).unwrap();
    assert!(matches!(bus.try_recv(), Ok(BusMessage::PreferencesChanged)));
    for refused in [mgr.add_preference("responda em português.", PreferenceSource::User), mgr.add_preference(" ", PreferenceSource::User)] {
        assert!(matches!(refused, Err(ManagerError::Invalid(_))), "{refused:?}");
    }
    // Trocar só a caixa ou o ponto do próprio item vale.
    assert_eq!(mgr.edit_preference(first.id, "Responda em Português.", None).unwrap().text, "Responda em Português.");
    for at in 1..MAX_ITEMS {
        mgr.add_preference(&format!("Regra {at}"), PreferenceSource::User).unwrap();
    }
    let full = mgr.add_preference("Mais uma", PreferenceSource::User).unwrap_err().to_string();
    assert!(full.contains("no máximo 20"), "{full}");
    assert_eq!(mgr.edit_preference(Uuid::nil(), "x", None).unwrap_err().code(), "preference_not_found");
    assert_eq!(mgr.remove_preference(Uuid::nil(), None).unwrap_err().code(), "preference_not_found");
    assert_eq!(mgr.preferences().unwrap().len(), MAX_ITEMS);
}

#[tokio::test]
async fn o_assistente_propoe_e_so_o_clique_guarda() {
    let mgr = manager();
    let project = mgr.add_project(folder().to_str().unwrap(), Some("Loja".into())).unwrap();
    let options = SubmitOptions { meta: [(META_ROLE.to_owned(), ROLE_CONVERSATION.to_owned())].into(), ..SubmitOptions::default() };
    let chat = mgr.submit_with(TaskSpec { chat: true, ..spec(&folder()) }, options).unwrap().0.id;
    settled(&mgr, chat).await;
    let ask = async |tool: &str, arguments: Value| {
        let reply = mgr.assistant_call(chat, tool, &arguments).await.unwrap();
        assert!(reply.starts_with("pendente"), "{reply}");
        mgr.assistant_actions(chat).unwrap().into_iter().find(|a| a.state == ActionState::Pending).unwrap()
    };

    // No nível total (o padrão) também espera: a linha alcança todo agent.
    let asked = ask("preference_save", json!({ "text": "PR sempre com\nimagens" })).await;
    assert_eq!((asked.summary.as_str(), asked.guarded), ("Guardar para toda tarefa nova: PR sempre com imagens", true));
    assert!(mgr.preferences().unwrap().is_empty());
    assert_eq!(mgr.assistant_decide(chat, asked.id, true).await.unwrap().state, ActionState::Done);
    let saved = mgr.preferences().unwrap().remove(0);
    assert_eq!((saved.text.as_str(), saved.source), ("PR sempre com imagens", PreferenceSource::Assistant));

    let asked = ask("preference_save", json!({ "text": "PR com imagens de antes e depois", "preference": saved.id })).await;
    assert_eq!(asked.summary, "Trocar a preferência “PR sempre com imagens” por: PR com imagens de antes e depois");
    mgr.assistant_decide(chat, asked.id, true).await.unwrap();
    assert_eq!(mgr.preferences().unwrap()[0].text, "PR com imagens de antes e depois");

    // A de um projeto só entra nas instruções dele, que já existiam.
    mgr.update_project(project.id, None, Some("Use pnpm.".into()), None).unwrap();
    let asked = ask("preference_save", json!({ "text": "Rode o lint antes do commit", "project": "loja" })).await;
    assert_eq!(asked.summary, "Acrescentar às instruções do projeto Loja: Rode o lint antes do commit");
    mgr.assistant_decide(chat, asked.id, true).await.unwrap();
    assert_eq!(mgr.project(project.id).unwrap().instructions, "Use pnpm.\n- Rode o lint antes do commit");
    assert!(mgr.add_project_instruction(project.id, "rode o lint antes do commit.").is_err(), "não repete a linha");
    let read: Value = serde_json::from_str(&mgr.assistant_call(chat, "preferences", &json!({ "project": "Loja" })).await.unwrap()).unwrap();
    assert_eq!(read["preferences"][0]["from"], "assistant");
    assert_eq!(read["project"]["instructions"], "Use pnpm.\n- Rode o lint antes do commit");

    let asked = ask("preference_remove", json!({ "preference": saved.id })).await;
    assert_eq!(asked.summary, "Apagar a preferência: PR com imagens de antes e depois");
    mgr.assistant_decide(chat, asked.id, true).await.unwrap();
    assert!(mgr.preferences().unwrap().is_empty());

    for (tool, arguments, says) in [
        ("preference_save", json!({ "text": "Use ghp_abcdefghijklmnopqrstuvwxyz0123456789" }), "cofre"),
        ("preference_save", json!({ "text": "x", "project": "Loja", "preference": saved.id }), "sem `project`"),
        ("preference_remove", json!({ "preference": "todas" }), "não há"),
    ] {
        let error = mgr.assistant_call(chat, tool, &arguments).await.unwrap_err().to_string();
        assert!(error.contains(says), "{arguments}: {error}");
    }
}

#[test]
fn vao_e_voltam_no_pacote_de_configuracao() {
    let from = manager();
    from.add_preference("Responda em português", PreferenceSource::User).unwrap();
    from.add_preference("PR com imagens", PreferenceSource::Assistant).unwrap();
    let mut bundle = av_core::bundle::export(&from).unwrap();
    assert_eq!(bundle.preferences, ["Responda em português", "PR com imagens"]);

    let to = manager();
    to.add_preference("responda em português.", PreferenceSource::User).unwrap();
    bundle.preferences.push("Token: ghp_abcdefghijklmnopqrstuvwxyz0123456789".into());
    let report = av_core::bundle::import(&to, bundle).unwrap();
    assert_eq!((report.preferences_added, report.warnings.len()), (1, 1), "{report:?}");
    assert!(!report.warnings[0].contains("ghp_"), "o aviso não repete o segredo: {}", report.warnings[0]);
    let texts: Vec<String> = to.preferences().unwrap().into_iter().map(|p| p.text).collect();
    assert_eq!(texts, ["responda em português.", "PR com imagens"]);
}
