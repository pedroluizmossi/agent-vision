//! Os bots pelas sessões do terminal (`av mcp`, ADR 0034): `list_bots` e `ask_bot`, o teto dos terminais e o alcance
//! de `wait`/`result` sobre a execução pedida.

use std::collections::HashMap;
use std::path::PathBuf;

use av_core::docbot::{BotInput, BotLinkInput, LinkEdit, PublishWhen};
use av_core::orchestration::{BOT_TOOLS, TOOLS, call, call_from_terminal, terminal_tools};
use av_core::{AgentKind, Autonomy, Limits, Manager, PresetInput, Store};
use serde_json::{Value, json};
use uuid::Uuid;

fn fake_claude() -> HashMap<AgentKind, PathBuf> {
    let dir = std::env::temp_dir().join(format!("av-test-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let bin = av_fake_cli::sh(&dir.join("claude"), r#"echo '{"type":"result","subtype":"success","result":"revisado"}'"#);
    HashMap::from([(AgentKind::ClaudeCode, bin)])
}

fn manager() -> Manager {
    Manager::with_binaries(Store::in_memory().unwrap(), fake_claude()).unwrap()
}

fn preset(mgr: &Manager, name: &str, autonomy: Autonomy) -> av_core::Preset {
    mgr.create_preset(PresetInput {
        name: name.into(),
        description: String::new(),
        agent: AgentKind::ClaudeCode,
        model: None,
        effort: None,
        autonomy,
        isolated: false,
        instructions: String::new(),
        delegates_to: Vec::new(),
        max_cost_usd: None,
        code_index: false,
        ai_memory: false,
        mcp_servers: Vec::new(),
        plugin_tools: Vec::new(),
        commands: Vec::new(),
        connections: Vec::new(),
        skills: Vec::new(),
        avatar: None,
    })
    .unwrap()
}

/// O bot `name`, com missão, na casa `home`.
fn new_bot(mgr: &Manager, name: &str, home: Uuid, preset_id: Option<Uuid>) -> av_core::docbot::Bot {
    let input = BotInput { name: name.into(), instructions: "Faça.".into(), preset_id, home_project: Some(home), ..BotInput::default() };
    mgr.save_bot(None, input).unwrap()
}

/// Uma pasta nova e canônica no temporário (fora de um repositório: a execução roda na própria pasta).
fn folder() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("av-hub-bots-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    av_core::paths::canonicalize(&dir).unwrap()
}

fn json_of(text: &str) -> Value {
    serde_json::from_str(text).unwrap_or_else(|e| panic!("{e}: {text}"))
}

#[test]
fn ferramentas_dos_bots_no_terminal() {
    let terminal: Vec<String> = terminal_tools().iter().map(|t| t["name"].as_str().unwrap().to_owned()).collect();
    for tool in BOT_TOOLS {
        assert!(terminal.contains(&tool.name.to_owned()), "{}", tool.name);
        // Fora de `TOOLS`: a extensão do Oh My Pi não as registra (as tarefas as recebem pelo MCP do daemon).
        assert!(!TOOLS.iter().any(|t| t.name == tool.name), "{}", tool.name);
    }
    let ask = terminal_tools().into_iter().find(|t| t["name"] == "ask_bot").unwrap();
    assert_eq!(ask["inputSchema"]["required"], json!(["bot"]));
    assert_eq!((ask["annotations"]["readOnlyHint"].clone(), ask["annotations"]["destructiveHint"].clone()), (json!(false), json!(true)));
    let list = terminal_tools().into_iter().find(|t| t["name"] == "list_bots").unwrap();
    assert_eq!(list["annotations"]["readOnlyHint"], true);
}

#[tokio::test]
async fn terminal_lista_e_pede_ao_bot_no_teto_e_acompanha_a_execucao() {
    let mgr = manager();
    let (api_dir, docs_dir) = (folder(), folder());
    let api = mgr.add_project(api_dir.to_str().unwrap(), Some("api".into())).unwrap();
    let docs = mgr.add_project(docs_dir.to_str().unwrap(), Some("docs".into())).unwrap();
    let bot = mgr
        .save_bot(
            None,
            BotInput {
                name: "Revisor".into(),
                description: "Revisa o que muda na API.".into(),
                instructions: "Confira se a documentação acompanha a API.".into(),
                home_project: Some(api.id),
                ..BotInput::default()
            },
        )
        .unwrap();
    let cwd = api_dir.display().to_string();
    let one = mgr.terminal_caller("sessao-bot-um", "kiro-cli", &cwd).unwrap().unwrap();
    let two = mgr.terminal_caller("sessao-bot-dois", "kiro-cli", &cwd).unwrap().unwrap();

    // A lista diz o que o bot faz e onde.
    let list = json_of(&call_from_terminal(&mgr, &one, "list_bots", &json!({})).await.unwrap());
    let listed = &list["bots"][0];
    assert_eq!((listed["bot"].as_str(), listed["home_project"].as_str()), (Some("Revisor"), Some("api")));
    assert_eq!((listed["id"].clone(), listed["mission"].as_str()), (json!(bot.id), Some("Confira se a documentação acompanha a API.")));
    assert_eq!((listed["paused"].clone(), listed["schedules"].clone()), (json!(false), json!([])));

    // Uma tarefa que não está rodando não pede a bots (as que rodam: `tests/bot_parent.rs`).
    let err = call(&mgr, Uuid::new_v4(), "ask_bot", &json!({ "bot": "Revisor" })).await.unwrap_err();
    assert!(err.contains("em execução"), "{err}");

    // Pedir: a execução do pedido direto, que a sessão alcança.
    let asked = |who, args: Value| {
        let mgr = mgr.clone();
        async move { call_from_terminal(&mgr, &who, "ask_bot", &args).await }
    };
    let out = json_of(&asked(one.clone(), json!({ "bot": "revisor", "prompt": "Confira o README" })).await.unwrap());
    let id: Uuid = out["id"].as_str().unwrap().parse().unwrap();
    assert_eq!((out["bot"].as_str(), out["title"].as_str()), (Some("Revisor"), Some("Revisor: Confira o README")));
    let task = mgr.get_task(id).unwrap();
    assert_eq!((task.spec.cwd.as_str(), task.terminal.clone()), (cwd.as_str(), None));
    assert_eq!(task.meta.get("bot.source").map(String::as_str), Some("manual"));
    assert_eq!(task.meta.get(av_core::manager::hub::BOT_TERMINAL_META).map(String::as_str), Some("sessao-bot-um"));
    let waited = json_of(&call_from_terminal(&mgr, &one, "wait", &json!({ "ids": [id.to_string()], "timeout_seconds": 10 })).await.unwrap());
    assert_eq!(waited["tasks"][0]["id"], id.to_string(), "{waited}");
    let result = call_from_terminal(&mgr, &one, "result", &json!({ "id": id.to_string() })).await.unwrap();
    assert!(result.contains("revisado"), "{result}");
    // Outra sessão não alcança.
    let err = call_from_terminal(&mgr, &two, "result", &json!({ "id": id.to_string() })).await.unwrap_err();
    assert!(err.contains("nenhuma subtarefa sua"), "{err}");

    // Só num projeto que o bot alcança: a casa ou uma ponta dos vínculos.
    let err = asked(one.clone(), json!({ "bot": "Revisor", "project": "docs" })).await.unwrap_err();
    assert!(err.contains("não alcança o projeto docs"), "{err}");
    let link = mgr
        .save_link(
            None,
            BotLinkInput {
                id: None,
                name: String::new(),
                from_project: api.id,
                to_project: docs.id,
                role: "portal".into(),
                read: Vec::new(),
                surface: Vec::new(),
                edit: LinkEdit::Off,
                ceiling: Autonomy::Edit,
                publish: PublishWhen::OnSourceRelease,
                instructions: String::new(),
            },
        )
        .unwrap();
    let linked = BotInput {
        name: bot.name.clone(),
        instructions: bot.instructions.clone(),
        home_project: Some(api.id),
        link_ids: vec![link.id],
        ..BotInput::default()
    };
    mgr.save_bot(Some(bot.id), linked).unwrap();

    // Em outro projeto, pelo nome; o teto de lá também vale.
    let out = json_of(&asked(one.clone(), json!({ "bot": "Revisor", "prompt": "Veja o portal", "project": "docs" })).await.unwrap());
    let other: Uuid = out["id"].as_str().unwrap().parse().unwrap();
    assert_eq!(mgr.get_task(other).unwrap().spec.cwd, docs_dir.display().to_string());
    call_from_terminal(&mgr, &one, "wait", &json!({ "ids": [other.to_string()], "timeout_seconds": 10 })).await.unwrap();
    // Baixar o teto lá vale para a execução que já existe, mesmo com o teto da sessão em `full`.
    mgr.set_terminal_delegation(docs.id, Some(Autonomy::ReadOnly)).unwrap();
    for tool in ["send", "merge", "discard"] {
        let err = call_from_terminal(&mgr, &one, tool, &json!({ "id": other.to_string(), "message": "mais" })).await.unwrap_err();
        assert!(err.contains("não permite mais"), "{tool}: {err}");
    }
    mgr.set_terminal_delegation(docs.id, None).unwrap();
    let err = call_from_terminal(&mgr, &one, "send", &json!({ "id": other.to_string(), "message": "mais" })).await.unwrap_err();
    assert!(err.contains("não permite mais"), "desligado lá: {err}");
    let err = asked(one.clone(), json!({ "bot": "Revisor", "project": "docs" })).await.unwrap_err();
    assert!(err.contains("não deixa os terminais"), "{err}");

    // O reenvio é de quem reenviou: não leva a marca da sessão nem entra no alcance dela.
    let again = mgr.retry(id).unwrap();
    assert_eq!(again.meta.get("bot.id"), task.meta.get("bot.id"));
    assert!(!again.meta.contains_key(av_core::manager::hub::BOT_TERMINAL_META), "{:?}", again.meta);
    assert!(!mgr.terminal_children(&one).unwrap().iter().any(|t| t.id == again.id));

    // O bot que pede aprovação (`ask`) não roda pelo terminal: ninguém aprovaria lá.
    let asking = preset(&mgr, "Com aprovação", Autonomy::Ask);
    new_bot(&mgr, "Aprovador", api.id, Some(asking.id));
    let err = asked(one.clone(), json!({ "bot": "Aprovador" })).await.unwrap_err();
    assert!(err.contains("a aprovação só aparece no app"), "{err}");

    // Bot que não existe, projeto que não existe.
    assert!(asked(one.clone(), json!({ "bot": "Outro" })).await.unwrap_err().contains("não existe"));
    assert!(asked(one.clone(), json!({ "bot": "Revisor", "project": "nenhum" })).await.unwrap_err().contains("não existe"));
    assert!(asked(one.clone(), json!({})).await.unwrap_err().contains("`bot`"));

    // Acima do teto da sessão: recusa antes de abrir.
    let full = preset(&mgr, "Sem freio", Autonomy::Full);
    new_bot(&mgr, "Forte", api.id, Some(full.id));
    mgr.set_terminal_delegation(api.id, Some(Autonomy::Edit)).unwrap();
    let edit_only = mgr.terminal_caller("sessao-bot-um", "kiro-cli", &cwd).unwrap().unwrap();
    let before = mgr.terminal_children(&edit_only).unwrap().len();
    let err = asked(edit_only.clone(), json!({ "bot": "forte" })).await.unwrap_err();
    assert!(err.contains("autonomia full"), "{err}");
    assert_eq!(mgr.terminal_children(&edit_only).unwrap().len(), before, "nada foi aberto");

    // As execuções pedidas são da sessão, em qualquer projeto; `wait` sem ids as espera (já vistas, volta vazio).
    let children: Vec<Uuid> = mgr.terminal_children(&edit_only).unwrap().iter().map(|t| t.id).collect();
    assert_eq!(children, vec![id, other]);
    let all = json_of(&call_from_terminal(&mgr, &edit_only, "wait", &json!({ "timeout_seconds": 10 })).await.unwrap());
    assert_eq!(all["done"], true, "{all}");
    wait_settled(&mgr, again.id).await;
}

async fn wait_settled(mgr: &Manager, id: Uuid) {
    let mut rx = mgr.subscribe();
    tokio::time::timeout(std::time::Duration::from_secs(10), async {
        while !mgr.get_task(id).unwrap().status.is_settled() {
            let _ = rx.recv().await;
        }
    })
    .await
    .expect("tarefa não terminou a tempo");
}

#[tokio::test]
async fn execucoes_pedidas_contam_nos_limites_da_sessao_como_as_delegadas() {
    let limits = Limits { max_tree_tasks: 2, ..Limits::default() };
    let mgr = Manager::with_limits(Store::in_memory().unwrap(), fake_claude(), limits).unwrap();
    let dir = folder();
    let project = mgr.add_project(dir.to_str().unwrap(), Some("api".into())).unwrap();
    new_bot(&mgr, "Revisor", project.id, None);
    let cwd = dir.display().to_string();
    let one = mgr.terminal_caller("sessao-limite-1", "kiro-cli", &cwd).unwrap().unwrap();
    let delegate = json!({ "agent": "claude", "prompt": "oi", "isolated": false });
    let ask = json!({ "bot": "Revisor", "prompt": "Revise." });

    call_from_terminal(&mgr, &one, "delegate", &delegate).await.unwrap();
    call_from_terminal(&mgr, &one, "ask_bot", &ask).await.unwrap();
    // A terceira passa do limite, pedida ao bot ou delegada.
    let err = call_from_terminal(&mgr, &one, "ask_bot", &ask).await.unwrap_err();
    assert!(err.contains("AV_MAX_TREE_TASKS"), "{err}");
    let err = call_from_terminal(&mgr, &one, "delegate", &delegate).await.unwrap_err();
    assert!(err.contains("AV_MAX_TREE_TASKS"), "{err}");
    assert_eq!(mgr.terminal_children(&one).unwrap().len(), 2);
    // Outra sessão tem o limite dela.
    let two = mgr.terminal_caller("sessao-limite-2", "kiro-cli", &cwd).unwrap().unwrap();
    call_from_terminal(&mgr, &two, "ask_bot", &ask).await.unwrap();
    call_from_terminal(&mgr, &one, "wait", &json!({ "timeout_seconds": 10 })).await.unwrap();
    call_from_terminal(&mgr, &two, "wait", &json!({ "timeout_seconds": 10 })).await.unwrap();
}
