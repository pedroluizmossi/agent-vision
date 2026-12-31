//! As regras do usuário (ADRs 0108 e 0115): entram nas tarefas novas do dono, uma vez só, e o reenvio leva as de agora.
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use av_core::assistant::{ActionState, META_ROLE, ROLE_CONVERSATION};
use av_core::manager::RuleState;
use av_core::preferences::{MAX_ITEMS, MemorySettings, PreferenceInput, PreferenceSource, RuleOwner};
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
    mgr.edit_preference(old.id, "PR com imagens de antes e depois", None, None).unwrap();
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
    assert_eq!(mgr.edit_preference(first.id, "Responda em Português.", None, None).unwrap().text, "Responda em Português.");
    for at in 1..MAX_ITEMS {
        mgr.add_preference(&format!("Regra {at}"), PreferenceSource::User).unwrap();
    }
    let full = mgr.add_preference("Mais uma", PreferenceSource::User).unwrap_err().to_string();
    assert!(full.contains("no máximo 20"), "{full}");
    assert_eq!(mgr.edit_preference(Uuid::nil(), "x", None, None).unwrap_err().code(), "preference_not_found");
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

    // A de um projeto só é uma regra dele; as instruções que ele tem ficam como estão.
    mgr.update_project(project.id, None, Some("Use pnpm.".into()), None).unwrap();
    let asked = ask("preference_save", json!({ "text": "Rode o lint antes do commit", "project": "loja" })).await;
    assert_eq!(asked.summary, "Guardar para o projeto Loja: Rode o lint antes do commit");
    mgr.assistant_decide(chat, asked.id, true).await.unwrap();
    assert_eq!(mgr.preferences().unwrap()[1].owner, RuleOwner::Project { id: project.id });
    let asked = ask("preference_save", json!({ "text": "Responda em uma frase", "only_assistant": true })).await;
    assert_eq!(asked.summary, "Guardar só para o Assistente: Responda em uma frase");
    mgr.assistant_decide(chat, asked.id, true).await.unwrap();
    assert_eq!(mgr.preferences().unwrap()[2].owner, RuleOwner::Assistant);
    let read: Value = serde_json::from_str(&mgr.assistant_call(chat, "preferences", &json!({ "project": "Loja" })).await.unwrap()).unwrap();
    assert_eq!(read["preferences"][0]["from"], "assistant");
    let owners: Vec<&str> = read["preferences"].as_array().unwrap().iter().filter_map(|p| p["for"].as_str()).collect();
    assert_eq!(owners, ["todo agent", "projeto Loja", "Assistente"]);
    assert_eq!(read["project"]["instructions"], "Use pnpm.");

    let asked = ask("preference_remove", json!({ "preference": saved.id })).await;
    assert_eq!(asked.summary, "Apagar a preferência: PR com imagens de antes e depois");
    mgr.assistant_decide(chat, asked.id, true).await.unwrap();
    assert!(mgr.preferences().unwrap().iter().all(|p| p.id != saved.id));

    for (tool, arguments, says) in [
        ("preference_save", json!({ "text": "Use ghp_abcdefghijklmnopqrstuvwxyz0123456789" }), "cofre"),
        ("preference_save", json!({ "text": "x", "project": "Loja", "preference": saved.id }), "sem `project`"),
        ("preference_save", json!({ "text": "x", "project": "Loja", "only_assistant": true }), "não os dois"),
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
    from.add_rule(PreferenceInput { text: "Seja breve".into(), owner: RuleOwner::Assistant, ..Default::default() }, PreferenceSource::User).unwrap();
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

fn rule(text: &str, owner: RuleOwner) -> PreferenceInput {
    PreferenceInput { text: text.into(), owner, ..Default::default() }
}

#[test]
fn cada_dono_tem_o_seu_limite_e_as_suas_iguais_e_leva_tudo_ao_sair() {
    let mgr = manager();
    let shop = RuleOwner::Project { id: mgr.add_project(folder().to_str().unwrap(), Some("Loja".into())).unwrap().id };
    let bot = mgr.save_bot(None, serde_json::from_value(json!({ "name": "Revisor", "instructions": "Revise" })).unwrap()).unwrap();
    let robot = RuleOwner::Bot { id: bot.id };
    for at in 0..MAX_ITEMS {
        mgr.add_rule(rule(&format!("Regra {at}"), shop), PreferenceSource::User).unwrap();
    }
    assert!(mgr.add_rule(rule("Mais uma", shop), PreferenceSource::User).unwrap_err().to_string().contains("no máximo 20"));
    // O mesmo texto vale noutro dono, mas não duas vezes no mesmo, nem ao trocar de dono.
    let own = mgr.add_rule(rule("Regra 1", robot), PreferenceSource::User).unwrap();
    assert!(mgr.add_rule(rule("regra 1.", robot), PreferenceSource::User).is_err());
    assert!(mgr.edit_preference(own.id, "Regra nova", Some(shop), None).unwrap_err().to_string().contains("no máximo 20"));
    let moved = mgr.edit_preference(own.id, "Regra 1", Some(RuleOwner::Everywhere), None).unwrap();
    assert_eq!((moved.id, moved.owner), (own.id, RuleOwner::Everywhere));
    assert_eq!(mgr.edit_preference(own.id, "Regra um", None, None).unwrap().owner, RuleOwner::Everywhere, "sem dono no pedido, fica o que tem");
    for gone in [RuleOwner::Project { id: Uuid::nil() }, RuleOwner::Bot { id: Uuid::nil() }] {
        assert!(mgr.add_rule(rule("x", gone), PreferenceSource::User).unwrap_err().code().ends_with("not_found"));
    }

    mgr.add_rule(rule("Só comente", robot), PreferenceSource::User).unwrap();
    mgr.delete_bot(bot.id).unwrap();
    let RuleOwner::Project { id } = shop else { unreachable!() };
    mgr.remove_project(id).unwrap();
    assert_eq!(mgr.preferences().unwrap().iter().map(|p| p.text.as_str()).collect::<Vec<_>>(), ["Regra um"]);
}

#[tokio::test]
async fn o_agent_sugere_e_o_usuario_aceita_ou_descarta() {
    let mgr = manager();
    let dir = folder();
    let shop = RuleOwner::Project { id: mgr.add_project(dir.to_str().unwrap(), Some("Loja".into())).unwrap().id };
    let chat = settled(&mgr, mgr.submit(spec(&dir)).unwrap().id).await.id;

    let (first, state) = mgr.suggest_rule(chat, "Rode o lint antes do commit", Some("roda o lint"), false).unwrap();
    assert_eq!(state, RuleState::Suggested);
    assert_eq!(mgr.suggest_rule(chat, "rode o lint antes do commit.", None, false).unwrap(), (first, RuleState::Known));
    let (second, _) = mgr.suggest_rule(chat, "PR com imagens", None, true).unwrap();
    let open = mgr.rule_suggestions().unwrap();
    assert_eq!(open.iter().map(|s| (s.id, s.owner)).collect::<Vec<_>>(), [(second, RuleOwner::Everywhere), (first, shop)], "da mais nova para a mais antiga");
    assert_eq!((open[1].said.as_deref(), open[1].task_id), (Some("roda o lint"), Some(chat)));
    assert!(mgr.preferences().unwrap().is_empty(), "nada vale sem o usuário");

    // Aceita com o texto trocado: o id e a origem ficam. A descartada não volta.
    let kept = mgr.accept_rule(first, Some("Rode o lint antes de cada commit".into()), None).unwrap();
    assert_eq!((kept.id, kept.owner, kept.source, kept.task_id), (first, shop, PreferenceSource::Agent, Some(chat)));
    mgr.dismiss_rule(second).unwrap();
    assert_eq!(mgr.suggest_rule(chat, "pr com imagens", None, false).unwrap(), (second, RuleState::Known));
    assert!(mgr.rule_suggestions().unwrap().is_empty());
    assert_eq!(mgr.dismiss_rule(second).unwrap_err().code(), "preference_not_found");

    // O Desfazer de "Esquecer" traz a própria regra; noutro dono, o mesmo texto é outra.
    mgr.remove_preference(first, None).unwrap();
    assert_ne!(mgr.add_rule(rule(&kept.text, RuleOwner::Everywhere), PreferenceSource::User).unwrap().id, first);
    assert_eq!(mgr.add_rule(rule(&kept.text, shop), PreferenceSource::User).unwrap(), kept);
    mgr.edit_preference(first, "Rode o lint e os testes", None, None).unwrap();
    assert_ne!(mgr.add_rule(rule(&kept.text, shop), PreferenceSource::User).unwrap().id, first, "a que já voltou não volta de novo");

    let off = MemorySettings { suggestions: false, ..mgr.memory_settings().unwrap() };
    assert!(off.start, "ligada por padrão");
    mgr.set_memory_settings(off).unwrap();
    assert!(mgr.suggest_rule(chat, "Outra", None, false).is_err());
}
