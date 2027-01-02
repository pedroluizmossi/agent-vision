//! O assistente que controla o agent-vision (ADR 0039): quem recebe as ferramentas, os dois níveis, a regra da
//! pasta, o teto por hora e o fim de cada pedido, com uma CLI falsa.
mod provider;

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::time::Duration;

use av_core::assistant::{ActionState, AssistantLevel, DecidedBy, META_FROM, META_LEVEL, META_ROLE, ROLE_CONVERSATION};
use av_core::{AgentKind, Autonomy, EventKind, Limits, Manager, ManagerError, Store, SubmitOptions, Task, TaskSpec};
use serde_json::{Value, json};
use uuid::Uuid;

fn folder() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("av-assistant-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    av_core::paths::canonicalize(&dir).unwrap()
}

fn manager(limits: Limits) -> Manager {
    answering(limits, "Certo.")
}

/// A CLI falsa que encerra todo turno com `reply`.
fn answering(limits: Limits, reply: &str) -> Manager {
    let claude = av_fake_cli::sh(
        &folder().join("claude"),
        &format!(r#"echo '{{"type":"system","subtype":"init","session_id":"sessao","model":"fake"}}'
echo '{{"type":"result","subtype":"success","result":"{reply}"}}'"#),
    );
    Manager::with_limits(Store::in_memory().unwrap(), HashMap::from([(AgentKind::ClaudeCode, claude)]), limits).unwrap()
}

fn spec(cwd: &std::path::Path, prompt: &str) -> TaskSpec {
    serde_json::from_value(json!({ "agent": "claude_code", "prompt": prompt, "cwd": cwd, "autonomy": "read_only", "chat": true })).unwrap()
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

/// A conversa do assistente, como o app a abre: um chat com a meta que só o token mestre grava.
async fn conversation(mgr: &Manager, level: Option<&str>) -> Task {
    let mut meta = BTreeMap::from([(META_ROLE.to_owned(), ROLE_CONVERSATION.to_owned())]);
    if let Some(level) = level {
        meta.insert(META_LEVEL.to_owned(), level.to_owned());
    }
    let (task, _) = mgr.submit_with(spec(&folder(), "oi"), SubmitOptions { meta, ..SubmitOptions::default() }).unwrap();
    settled(mgr, task.id).await
}

fn parsed(text: &str) -> Value {
    serde_json::from_str(text).unwrap_or_else(|e| panic!("resposta fora do JSON ({e}): {text}"))
}

#[tokio::test]
async fn so_a_conversa_do_assistente_chama_as_ferramentas() {
    let mgr = manager(Limits::default());
    let plain = settled(&mgr, mgr.submit(spec(&folder(), "sem a marca")).unwrap().id).await;
    assert!(!Manager::uses_assistant_tools(&plain));
    let refused = mgr.assistant_call(plain.id, "projects", &json!({})).await.unwrap_err();
    assert!(matches!(&refused, ManagerError::Invalid(m) if m.contains("conversa do assistente")), "{refused}");
    // A mudança também confere a conversa antes de tudo.
    assert!(mgr.assistant_call(plain.id, "project_add", &json!({ "path": folder() })).await.is_err());
    assert!(mgr.assistant_actions(plain.id).is_err());

    let chat = conversation(&mgr, None).await;
    assert!(Manager::uses_assistant_tools(&chat));
    assert_eq!(parsed(&mgr.assistant_call(chat.id, "projects", &json!({})).await.unwrap()), json!([]));
    let unknown = mgr.assistant_call(chat.id, "shell", &json!({})).await.unwrap_err();
    assert!(unknown.to_string().contains("ferramenta desconhecida"), "{unknown}");
}

#[tokio::test]
async fn no_nivel_perguntar_a_mudanca_espera_o_clique_e_o_resultado_volta_na_conversa() {
    let mgr = manager(Limits::default());
    assert_eq!(mgr.assistant_settings().unwrap().level, AssistantLevel::Full, "o padrão é o total");
    assert_eq!(mgr.set_assistant_level(AssistantLevel::Ask).unwrap().level, AssistantLevel::Ask);
    let chat = conversation(&mgr, None).await;
    let dir = folder();

    let reply = mgr.assistant_call(chat.id, "project_add", &json!({ "path": dir, "name": "Loja" })).await.unwrap();
    assert!(reply.starts_with("pendente") && reply.contains("não repita"), "{reply}");
    assert!(mgr.projects().unwrap().is_empty(), "nada executa antes do clique");
    let pending = mgr.assistant_actions(chat.id).unwrap();
    assert_eq!(pending.len(), 1);
    let action = &pending[0];
    assert_eq!((action.state, action.tool.as_str(), action.decided_by), (ActionState::Pending, "project_add", None));
    // O motivo mais específico vence: a pasta temporária fica fora da pasta do usuário.
    assert!(action.summary.contains("Loja") && action.reason.as_deref().unwrap().contains("fora da pasta"), "{action:?}");

    // Recusar: nada muda, e o assistente fica sabendo.
    let other = folder();
    mgr.assistant_call(chat.id, "project_add", &json!({ "path": other })).await.unwrap();
    let second = mgr.assistant_actions(chat.id).unwrap()[1].id;
    let denied = mgr.assistant_decide(chat.id, second, false).await.unwrap();
    assert_eq!((denied.state, denied.decided_by), (ActionState::Denied, Some(DecidedBy::User)));
    assert!(mgr.projects().unwrap().is_empty());
    let after_deny = settled(&mgr, chat.id).await;
    assert_eq!(after_deny.turns, 2, "a recusa chega como mensagem");

    // Aprovar executa com os argumentos conferidos no pedido.
    let done = mgr.assistant_decide(chat.id, action.id, true).await.unwrap();
    assert_eq!((done.state, done.decided_by), (ActionState::Done, Some(DecidedBy::User)), "{done:?}");
    let projects = mgr.projects().unwrap();
    assert_eq!((projects.len(), projects[0].name.as_str()), (1, "Loja"));
    assert_eq!(parsed(done.result.as_deref().unwrap())["id"], json!(projects[0].id));
    let told = settled(&mgr, chat.id).await;
    assert_eq!(told.turns, 3);
    let log = serde_json::to_string(&mgr.events(chat.id, None).unwrap()).unwrap();
    assert!(log.contains("O usuário aprovou: Cadastrar o projeto Loja") && log.contains("O usuário recusou"), "{log}");

    // Um pedido só tem um fim: o segundo clique não executa de novo.
    assert!(matches!(mgr.assistant_decide(chat.id, action.id, true).await, Err(ManagerError::Conflict(_))));
    assert!(matches!(mgr.assistant_decide(chat.id, second, true).await, Err(ManagerError::Conflict(_))));
    assert_eq!(mgr.projects().unwrap().len(), 1);
    // E o pedido de uma conversa não é respondido por outra.
    let outra = conversation(&mgr, None).await;
    mgr.assistant_call(outra.id, "project_add", &json!({ "path": folder() })).await.unwrap();
    let alheio = mgr.assistant_actions(outra.id).unwrap()[0].id;
    assert!(mgr.assistant_decide(chat.id, alheio, true).await.is_err());
}

#[tokio::test]
async fn no_nivel_total_delegar_executa_e_fica_registrado_e_a_pasta_fora_da_regra_pede_o_clique() {
    let mgr = manager(Limits { assistant_actions_per_hour: 2, ..Limits::default() });
    let chat = conversation(&mgr, None).await;
    let dir = folder();
    let project = mgr.add_project(dir.to_str().unwrap(), Some("App".into())).unwrap();

    // Delegar: subtarefa da conversa, com a origem marcada e autonomia `full`.
    let reply = mgr.assistant_call(chat.id, "task_delegate", &json!({ "project": "app", "prompt": "Corrija o login" })).await.unwrap();
    let created: Uuid = parsed(&reply)["id"].as_str().unwrap().parse().unwrap();
    let task = settled(&mgr, created).await;
    assert_eq!(task.meta.get(META_FROM), Some(&chat.id.to_string()));
    assert_eq!(task.parent_id, Some(chat.id), "a tarefa delegada fica ligada à conversa");
    assert!(!Manager::uses_assistant_tools(&task), "a tarefa delegada não herda o poder");
    assert_eq!((task.spec.autonomy, task.spec.cwd.as_str()), (Autonomy::Full, project.path.as_str()));
    let actions = mgr.assistant_actions(chat.id).unwrap();
    assert_eq!((actions.len(), actions[0].state, actions[0].decided_by), (1, ActionState::Done, Some(DecidedBy::Level)));
    assert!(actions[0].summary.starts_with("Delegar em App (Claude Code, full"), "{}", actions[0].summary);
    // O resultado volta sozinho: a conversa ganha um turno com a entrega, sem `task_wait`.
    let log = || serde_json::to_string(&mgr.events(chat.id, None).unwrap()).unwrap();
    let delivered = tokio::time::timeout(Duration::from_secs(10), async {
        while !log().contains(&created.to_string()) {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await;
    assert!(delivered.is_ok(), "a entrega da tarefa delegada não chegou à conversa: {}", log());
    settled(&mgr, chat.id).await;
    // E a lista de tarefas do assistente mostra a que ele delegou, com quem a criou.
    let listed = parsed(&mgr.assistant_call(chat.id, "conversations", &json!({"type":"task"})).await.unwrap());
    let row = listed.as_array().unwrap().iter().find(|t| t["id"] == json!(created)).expect("a tarefa delegada fora da lista");
    assert_eq!(row["parent"], json!(chat.id));

    // O teto que o usuário gravou no projeto vale: pedir acima dele recusa com o caminho; sem pedido, baixa.
    mgr.set_terminal_delegation(project.id, Some(Autonomy::ReadOnly)).unwrap();
    let full = json!({ "project": project.id, "prompt": "Rode tudo", "autonomy": "full" });
    let refused = mgr.assistant_call(chat.id, "task_delegate", &full).await.unwrap_err();
    assert!(refused.to_string().contains("tem o teto de autonomia read"), "{refused}");
    assert_eq!(mgr.assistant_actions(chat.id).unwrap().len(), 1, "argumento recusado não vira pedido");
    let reply = mgr.assistant_call(chat.id, "task_delegate", &json!({ "project": project.id, "prompt": "Rode tudo" })).await.unwrap();
    let created: Uuid = parsed(&reply)["id"].as_str().unwrap().parse().unwrap();
    assert_eq!(settled(&mgr, created).await.spec.autonomy, Autonomy::ReadOnly);
    mgr.set_terminal_delegation(project.id, Some(Autonomy::Full)).unwrap();

    // O teto por hora conta o que executou sem clique.
    let capped = mgr.assistant_call(chat.id, "task_delegate", &json!({ "project": "App", "prompt": "Mais uma" })).await.unwrap_err();
    assert!(capped.to_string().contains("AV_ASSISTANT_ACTIONS_PER_HOUR"), "{capped}");

    // A pasta temporária fica fora da pasta do usuário: mesmo no total, cadastrar pede o clique.
    let outside = folder();
    let reply = mgr.assistant_call(chat.id, "project_add", &json!({ "path": outside })).await.unwrap();
    assert!(reply.starts_with("pendente"), "{reply}");
    let pending = mgr.assistant_actions(chat.id).unwrap().into_iter().find(|a| a.state == ActionState::Pending).unwrap();
    assert!(pending.reason.as_deref().is_some_and(|r| r.contains("pasta")), "{pending:?}");
    // O que o usuário aprova não conta no teto.
    assert_eq!(mgr.assistant_decide(chat.id, pending.id, true).await.unwrap().state, ActionState::Done);
    assert_eq!(mgr.projects().unwrap().len(), 2);

    // As leituras mostram o que existe, sem o próprio assistente entre os agents.
    let tasks = parsed(&mgr.assistant_call(chat.id, "conversations", &json!({ "type":"task", "project": "App" })).await.unwrap());
    assert_eq!(tasks.as_array().unwrap().len(), 2, "{tasks}");
    let one = parsed(&mgr.assistant_call(chat.id, "conversation", &json!({ "id": &created.to_string()[..8] })).await.unwrap());
    assert_eq!((one["id"].as_str(), one["project"].as_str()), (Some(created.to_string().as_str()), Some("App")));
    let waited = parsed(&mgr.assistant_call(chat.id, "task_wait", &json!({ "ids": [created], "timeout_secs": 5 })).await.unwrap());
    assert_eq!(waited[0]["result"], "Certo.");
    mgr.ensure_assistant_preset(None, None).unwrap();
    let presets = mgr.assistant_call(chat.id, "presets", &json!({})).await.unwrap();
    assert!(!presets.contains("Orquestrador mestre"), "{presets}");
}

#[tokio::test]
async fn o_nivel_da_conversa_vale_sobre_o_padrao_e_argumento_errado_nao_vira_pedido() {
    let mgr = manager(Limits::default());
    // Padrão total, conversa em perguntar.
    let chat = conversation(&mgr, Some("ask")).await;
    let project = mgr.add_project(folder().to_str().unwrap(), Some("App".into())).unwrap();
    let reply = mgr.assistant_call(chat.id, "task_delegate", &json!({ "project": project.id, "prompt": "x" })).await.unwrap();
    assert!(reply.starts_with("pendente"), "{reply}");
    // Devolvida ao padrão, a próxima executa.
    let back = mgr.set_assistant_conversation_level(chat.id, None).unwrap();
    assert!(!back.meta.contains_key(META_LEVEL));
    let reply = mgr.assistant_call(chat.id, "task_delegate", &json!({ "project": project.id, "prompt": "y" })).await.unwrap();
    assert!(parsed(&reply)["id"].is_string(), "{reply}");
    assert_eq!(mgr.set_assistant_conversation_level(chat.id, Some(AssistantLevel::Ask)).unwrap().meta.get(META_LEVEL).map(String::as_str), Some("ask"));

    let before = mgr.assistant_actions(chat.id).unwrap().len();
    for (tool, args, wanted) in [
        ("project_add", json!({}), "`path` é obrigatório"),
        ("project_add", json!({ "path": "relativa" }), "caminho absoluto"),
        // Um caminho absoluto no sistema em que o teste roda (no Windows, `/x` não é).
        ("project_add", json!({ "path": folder().join("nao-existe") }), "não existe"),
        ("project_add", json!({ "path": project.path }), "já está cadastrado"),
        ("task_delegate", json!({ "project": "Outro", "prompt": "x" }), "não há projeto Outro"),
        ("task_delegate", json!({ "project": "App" }), "`prompt` é obrigatório"),
        ("task_delegate", json!({ "project": "App", "prompt": "x", "preset": "Ninguém" }), "não há o agent"),
        ("task_delegate", json!({ "project": "App", "prompt": "x", "autonomy": "tudo" }), "autonomia desconhecida"),
    ] {
        let refused = mgr.assistant_call(chat.id, tool, &args).await.unwrap_err();
        assert!(refused.to_string().contains(wanted), "{tool} {args}: {refused}");
    }
    assert_eq!(mgr.assistant_actions(chat.id).unwrap().len(), before);

    // O preset nasce uma vez, com a CLI pedida, só leitura no disco e sem para quem delegar por fora das ferramentas.
    let preset = mgr.ensure_assistant_preset(Some(AgentKind::Codex), Some(" gpt ".into())).unwrap();
    assert_eq!((preset.agent, preset.model.as_deref(), preset.autonomy), (AgentKind::Codex, Some("gpt"), Autonomy::ReadOnly));
    assert!(preset.delegates_to.is_empty() && preset.builtin.as_deref() == Some("assistant"));
    assert_eq!(mgr.ensure_assistant_preset(Some(AgentKind::ClaudeCode), None).unwrap().id, preset.id);
}

/// A CLI da conversa do assistente precisa receber o servidor MCP do daemon: sem ele as ferramentas existem e
/// ninguém as chama. A de um chat comum, só leitura e sem ferramentas, continua sem.
#[tokio::test]
async fn a_cli_da_conversa_recebe_o_servidor_mcp_e_a_de_um_chat_comum_nao() {
    let dir = folder();
    let seen = dir.join("visto");
    let claude = av_fake_cli::sh(
        &dir.join("claude"),
        &format!(
            r#"printf '%s|%s\n' "${{AV_MCP_TOKEN:+token}}" "$(printf '%s' "$*" | tr '\n' ' ')" >> '{}'
echo '{{"type":"system","subtype":"init","session_id":"sessao","model":"fake"}}'
echo '{{"type":"result","subtype":"success","result":"Certo."}}'"#,
            av_fake_cli::sh_path(&seen)
        ),
    );
    let mgr = Manager::with_binaries(Store::in_memory().unwrap(), HashMap::from([(AgentKind::ClaudeCode, claude)])).unwrap();
    mgr.enable_orchestration("http://127.0.0.1:1/mcp");

    let plain = settled(&mgr, mgr.submit(spec(&folder(), "sem a marca")).unwrap().id).await;
    let chat = conversation(&mgr, None).await;
    let log = std::fs::read_to_string(&seen).unwrap();
    let line = |id: Uuid| log.lines().find(|l| l.contains(&id.to_string())).map(str::to_owned);
    assert!(line(plain.id).is_none(), "o chat comum não recebe o MCP: {log}");
    let with_mcp = line(chat.id).unwrap_or_else(|| panic!("a conversa do assistente ficou sem o MCP: {log}"));
    assert!(with_mcp.starts_with("token|") && with_mcp.contains(&format!("/mcp/{}", chat.id)), "{with_mcp}");
}

/// Um repositório com um commit, para a tarefa isolada ter de onde abrir a worktree.
fn repo() -> PathBuf {
    let dir = folder();
    let repo = git2::Repository::init(&dir).unwrap();
    repo.config().unwrap().set_bool("core.autocrlf", false).unwrap();
    std::fs::write(dir.join("README.md"), "Projeto.\n").unwrap();
    let mut index = repo.index().unwrap();
    index.add_path(std::path::Path::new("README.md")).unwrap();
    index.write().unwrap();
    let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
    let sig = git2::Signature::now("Teste", "teste@example.com").unwrap();
    repo.commit(Some("HEAD"), &sig, &sig, "primeiro", &tree, &[]).unwrap();
    dir
}

#[tokio::test]
async fn mensagem_e_cancelamento_sem_clique_so_nas_tarefas_da_conversa_e_o_resto_segue_o_nivel() {
    let mgr = manager(Limits::default());
    let chat = conversation(&mgr, None).await;
    let project = mgr.add_project(folder().to_str().unwrap(), Some("App".into())).unwrap();

    // A tarefa que a conversa delegou recebe a mensagem direto, no nível total.
    let reply = mgr.assistant_call(chat.id, "task_delegate", &json!({ "project": "App", "prompt": "Corrija o login" })).await.unwrap();
    let mine: Uuid = parsed(&reply)["id"].as_str().unwrap().parse().unwrap();
    settled(&mgr, mine).await;
    let sent = mgr.assistant_call(chat.id, "task_message", &json!({ "id": mine, "text": "Rode os testes também" })).await.unwrap();
    assert_eq!(parsed(&sent)["id"], json!(mine), "{sent}");
    assert_eq!(settled(&mgr, mine).await.turns, 2);

    // A de outra origem pede o clique, mesmo no total; e uma conversa do assistente nunca é alvo.
    let theirs = settled(&mgr, mgr.submit(serde_json::from_value(json!({ "agent": "claude_code", "prompt": "Do usuário", "cwd": project.path, "autonomy": "full" })).unwrap()).unwrap().id).await;
    let reply = mgr.assistant_call(chat.id, "task_message", &json!({ "id": theirs.id, "text": "Mude tudo" })).await.unwrap();
    assert!(reply.starts_with("pendente") && reply.contains("não foi delegada por esta conversa"), "{reply}");
    assert_eq!(mgr.get_task(theirs.id).unwrap().turns, 1, "nada chega sem o clique");
    let pending = mgr.assistant_actions(chat.id).unwrap().into_iter().find(|a| a.state == ActionState::Pending).unwrap();
    assert!(!pending.guarded && pending.summary.starts_with("Mandar mensagem à tarefa Do usuário"), "{pending:?}");
    assert_eq!(mgr.assistant_decide(chat.id, pending.id, true).await.unwrap().state, ActionState::Done);
    assert_eq!(settled(&mgr, theirs.id).await.turns, 2);
    let outra = conversation(&mgr, None).await;
    for tool in ["task_message", "task_cancel", "task_delete"] {
        let refused = mgr.assistant_call(chat.id, tool, &json!({ "id": outra.id, "text": "x" })).await.unwrap_err();
        assert!(refused.to_string().contains("não é alvo"), "{tool}: {refused}");
    }
    let done = mgr.assistant_call(chat.id, "task_cancel", &json!({ "id": mine })).await.unwrap_err();
    assert!(done.to_string().contains("já terminou"), "{done}");

    // Espaço de trabalho e agent seguem o nível: no total, nascem na hora.
    let reply = mgr.assistant_call(chat.id, "workspace_create", &json!({ "name": "Loja", "projects": ["app"] })).await.unwrap();
    assert_eq!(parsed(&reply)["projects"], 1, "{reply}");
    let space = mgr.workspaces().unwrap().into_iter().find(|w| w.name == "Loja").unwrap();
    assert_eq!(space.projects, vec![project.id]);
    assert!(mgr.assistant_call(chat.id, "workspace_create", &json!({ "name": "loja" })).await.unwrap_err().to_string().contains("já existe"));
    let agent = json!({ "name": "Tradutor", "description": "Traduz textos.", "instructions": "Traduza para pt-BR.", "autonomy": "read_only" });
    mgr.assistant_call(chat.id, "preset_create", &agent).await.unwrap();
    let preset = mgr.presets().unwrap().into_iter().find(|p| p.name == "Tradutor").unwrap();
    assert_eq!((preset.agent, preset.autonomy, preset.isolated), (AgentKind::ClaudeCode, Autonomy::ReadOnly, false));
    let odd = json!({ "name": "Livre", "description": "x", "instructions": "x", "autonomy": "root" });
    assert!(mgr.assistant_call(chat.id, "preset_create", &odd).await.unwrap_err().to_string().contains("autonomia desconhecida"));
    // E dá para delegar ao agent recém-criado, pelo nome.
    let reply = mgr.assistant_call(chat.id, "task_delegate", &json!({ "project": "App", "prompt": "Traduza o README", "preset": "tradutor" })).await.unwrap();
    assert_eq!(parsed(&reply)["agent"], "Claude Code", "{reply}");
}

#[tokio::test]
async fn o_que_nao_tem_volta_pede_o_clique_em_qualquer_nivel() {
    let mgr = manager(Limits::default());
    assert_eq!(mgr.assistant_settings().unwrap().level, AssistantLevel::Full);
    let chat = conversation(&mgr, None).await;
    let dir = repo();
    let project = mgr.add_project(dir.to_str().unwrap(), Some("App".into())).unwrap();
    let reply = mgr.assistant_call(chat.id, "task_delegate", &json!({ "project": "App", "prompt": "Mude o README", "isolated": true })).await.unwrap();
    let isolated: Uuid = parsed(&reply)["id"].as_str().unwrap().parse().unwrap();
    assert!(settled(&mgr, isolated).await.has_open_worktree() || mgr.get_task(isolated).unwrap().worktree.is_some());

    // No nível total, nenhuma destas executa sem o clique, nem a tarefa que a própria conversa delegou.
    let asked = [
        ("service_create", json!({
            "project": "App", "name": "Web", "command": "pnpm dev", "env_file": ".env.local", "prepare": "pnpm install", "prepare_cwd": "web",
        }), "comando"),
        ("worktree_discard", json!({ "id": isolated }), "não tem volta"),
        ("task_delete", json!({ "id": isolated }), "não tem volta"),
        ("project_remove", json!({ "project": "App" }), "serviços"),
    ];
    for (tool, args, why) in &asked {
        let reply = mgr.assistant_call(chat.id, tool, args).await.unwrap();
        assert!(reply.starts_with("pendente") && reply.contains(why), "{tool}: {reply}");
    }
    let pending = mgr.assistant_actions(chat.id).unwrap().into_iter().filter(|a| a.state == ActionState::Pending).collect::<Vec<_>>();
    assert_eq!(pending.len(), 4);
    assert!(pending.iter().all(|a| a.guarded), "{pending:?}");
    assert!(mgr.services(Some(project.id)).unwrap().is_empty() && mgr.get_task(isolated).is_ok() && mgr.projects().unwrap().len() == 1);
    let by_tool = |tool: &str| pending.iter().find(|a| a.tool == tool).unwrap().id;

    // Argumento que não serve é recusado antes de virar pedido.
    let outside = json!({ "project": "App", "name": "Fora", "command": "x", "env_file": "../.env" });
    assert!(mgr.assistant_call(chat.id, "service_create", &outside).await.is_err());
    assert!(mgr.assistant_call(chat.id, "worktree_merge", &json!({ "id": chat.id })).await.is_err());
    assert!(mgr.assistant_call(chat.id, "service_create", &json!({ "project": "App", "name": "Web" })).await.unwrap_err().to_string().contains("`command`"));
    let plain = settled(&mgr, mgr.submit(serde_json::from_value(json!({ "agent": "claude_code", "prompt": "Sem worktree", "cwd": project.path, "autonomy": "full" })).unwrap()).unwrap().id).await;
    assert!(mgr.assistant_call(chat.id, "pull_publish", &json!({ "id": plain.id })).await.unwrap_err().to_string().contains("worktree aberta"));

    // Com o clique, cada uma executa: o serviço fica cadastrado, a worktree é descartada, a tarefa some e o projeto sai.
    let service = mgr.assistant_decide(chat.id, by_tool("service_create"), true).await.unwrap();
    assert_eq!((service.state, service.decided_by), (ActionState::Done, Some(DecidedBy::User)), "{service:?}");
    let input = mgr.services(Some(project.id)).unwrap().remove(0).input;
    assert_eq!((input.command.as_str(), input.env_file.as_deref()), ("pnpm dev", Some(".env.local")));
    let prepare = input.prepare.unwrap();
    assert_eq!((prepare.command.as_str(), prepare.cwd.as_str(), prepare.every_start), ("pnpm install", "web", true));
    if mgr.get_task(isolated).unwrap().has_open_worktree() {
        assert_eq!(mgr.assistant_decide(chat.id, by_tool("worktree_discard"), true).await.unwrap().state, ActionState::Done);
        assert!(!mgr.get_task(isolated).unwrap().has_open_worktree());
    }
    assert_eq!(mgr.assistant_decide(chat.id, by_tool("task_delete"), true).await.unwrap().state, ActionState::Done);
    assert!(mgr.get_task(isolated).is_err());
    // Recusado, o projeto fica.
    assert_eq!(mgr.assistant_decide(chat.id, by_tool("project_remove"), false).await.unwrap().state, ActionState::Denied);
    assert_eq!(mgr.projects().unwrap().len(), 1);
    mgr.assistant_call(chat.id, "project_remove", &json!({ "project": project.id })).await.unwrap();
    let again = mgr.assistant_actions(chat.id).unwrap().into_iter().find(|a| a.state == ActionState::Pending).unwrap();
    assert_eq!(mgr.assistant_decide(chat.id, again.id, true).await.unwrap().state, ActionState::Done);
    assert!(mgr.projects().unwrap().is_empty());
}

#[tokio::test]
async fn chamado_de_outra_conversa_o_assistente_so_muda_o_projeto_dela() {
    let mgr = manager(Limits::default());
    let app = mgr.add_project(folder().to_str().unwrap(), Some("App".into())).unwrap();
    let site = mgr.add_project(folder().to_str().unwrap(), Some("Site".into())).unwrap();
    let chat = settled(&mgr, mgr.submit(serde_json::from_value(json!({ "agent": "claude_code", "prompt": "oi", "cwd": app.path, "autonomy": "full", "chat": true })).unwrap()).unwrap().id).await;

    // Fora de um projeto, ou de dentro de uma conversa do assistente, não há o que chamar.
    let loose = settled(&mgr, mgr.submit(spec(&folder(), "sem projeto")).unwrap().id).await;
    assert!(mgr.assistant_ask(loose.id, "x", Vec::new()).unwrap_err().to_string().contains("projeto cadastrado"));
    let root = conversation(&mgr, None).await;
    assert!(mgr.assistant_ask(root.id, "x", Vec::new()).unwrap_err().to_string().contains("já é uma conversa do assistente"));
    assert!(mgr.assistant_ask(chat.id, "  ", Vec::new()).is_err());

    // A conversa do assistente nasce como subtarefa de quem chamou, com a autonomia de quem chamou
    // e com o projeto no alcance.
    let asked = mgr.assistant_ask(chat.id, "Delegue a correção do login", Vec::new()).unwrap();
    assert_eq!((asked.parent_id, asked.spec.autonomy, asked.spec.cwd.as_str()), (Some(chat.id), Autonomy::Full, app.path.as_str()));
    assert!(asked.spec.chat && asked.title.as_deref() == Some("Assistente: Delegue a correção do login"), "{:?}", asked.title);
    assert!(Manager::uses_assistant_tools(&asked));
    let helper = settled(&mgr, asked.id).await;
    // Uma referência sem texto escrito já é um pedido, e dá o título.
    let parts = serde_json::from_value(json!([{ "type": "reference", "kind": "item", "label": "#7 Login", "text": "o item" }])).unwrap();
    let cited = mgr.assistant_ask(chat.id, "", parts).unwrap();
    assert_eq!((cited.spec.parts.len(), cited.spec.prompt.as_str()), (1, ""));
    assert!(cited.title.as_deref().unwrap().starts_with("Assistente: #7 Login"), "{:?}", cited.title);
    settled(&mgr, cited.id).await;
    // A mãe recebe o resultado como entrega (um turno a mais) e não ganha as ferramentas.
    let parent = settled(&mgr, chat.id).await;
    assert!(parent.turns >= 2 && !Manager::uses_assistant_tools(&parent), "{}", parent.turns);
    assert!(mgr.assistant_call(chat.id, "projects", &json!({})).await.is_err());

    // No projeto da conversa, segue o nível (total): executa. Ler é livre, também os outros projetos.
    let reply = mgr.assistant_call(helper.id, "task_delegate", &json!({ "project": "App", "prompt": "Corrija o login" })).await.unwrap();
    let mine: Uuid = parsed(&reply)["id"].as_str().unwrap().parse().unwrap();
    let mine = settled(&mgr, mine).await;
    // E o que ele delega dali também não passa da autonomia de quem chamou.
    assert_eq!((mine.spec.cwd.as_str(), mine.spec.autonomy), (app.path.as_str(), Autonomy::Full));
    assert_eq!(parsed(&mgr.assistant_call(helper.id, "projects", &json!({})).await.unwrap()).as_array().unwrap().len(), 2);

    // Fora do alcance pede o clique em qualquer nível: outro projeto, e o que vale para todos.
    let outside = [
        ("task_delegate", json!({ "project": "Site", "prompt": "Mude o site" })),
        ("workspace_create", json!({ "name": "Tudo" })),
        ("preset_create", json!({ "name": "Tradutor", "description": "x", "instructions": "x" })),
    ];
    for (tool, args) in &outside {
        let reply = mgr.assistant_call(helper.id, tool, args).await.unwrap();
        assert!(reply.starts_with("pendente") && reply.contains("fora do projeto da conversa"), "{tool}: {reply}");
    }
    let theirs = settled(&mgr, mgr.submit(serde_json::from_value(json!({ "agent": "claude_code", "prompt": "No site", "cwd": site.path, "autonomy": "full" })).unwrap()).unwrap().id).await;
    let reply = mgr.assistant_call(helper.id, "task_message", &json!({ "id": theirs.id, "text": "x" })).await.unwrap();
    assert!(reply.starts_with("pendente"), "{reply}");
    assert!(mgr.workspaces().unwrap().is_empty() && mgr.get_task(theirs.id).unwrap().turns == 1);

    // Os pedidos aparecem também na conversa que chamou, e o clique vale: aprovado, executa no outro projeto.
    let listed = mgr.assistant_actions(chat.id).unwrap();
    assert_eq!(listed.iter().filter(|a| a.state == ActionState::Pending).count(), 4, "{listed:?}");
    assert!(listed.iter().all(|a| a.task_id == helper.id));
    // Fora do app, o pedido é da conversa que chamou, feito pelo Assistente, e sem dizer o que vai nele.
    let waits = mgr.user_waits(&mgr.get_task(chat.id).unwrap()).unwrap();
    assert_eq!(waits.iter().map(|w| (w.who.as_str(), w.tool.as_deref().unwrap())).collect::<Vec<_>>(), [
        ("Assistente", "delegar uma tarefa"), ("Assistente", "criar um espaço de trabalho"), ("Assistente", "criar um agent"), ("Assistente", "mandar mensagem a uma tarefa"),
    ]);
    assert!(!serde_json::to_string(&waits).unwrap().contains("Mude o site"));
    assert!(mgr.user_waits(&mgr.get_task(helper.id).unwrap()).unwrap().is_empty());
    let told: Vec<_> = mgr.changes_with_waits(0, 1000).unwrap().changes.into_iter().filter(|c| c.wait.is_some()).collect();
    assert_eq!(told.iter().map(|c| c.task_id).collect::<Vec<_>>(), [chat.id; 4]);
    let other = listed.iter().find(|a| a.tool == "task_delegate" && a.state == ActionState::Pending).unwrap();
    let done = mgr.assistant_decide(helper.id, other.id, true).await.unwrap();
    assert_eq!(done.state, ActionState::Done, "{done:?}");
    let created: Uuid = parsed(done.result.as_deref().unwrap())["id"].as_str().unwrap().parse().unwrap();
    assert_eq!(mgr.get_task(created).unwrap().spec.cwd, site.path);
    assert_eq!(mgr.user_waits(&mgr.get_task(chat.id).unwrap()).unwrap().len(), 3, "o respondido saiu");
    // Uma conversa que nunca chamou o assistente continua sem lista.
    assert!(mgr.assistant_actions(theirs.id).is_err());
}

/// Um repositório recém-criado ainda não tem de onde abrir uma worktree: a isolação padrão cede, a pedida não.
#[tokio::test]
async fn delegar_num_repositorio_sem_commits_roda_na_pasta_quando_a_worktree_e_so_o_padrao() {
    let mgr = manager(Limits::default());
    let chat = conversation(&mgr, None).await;
    let dir = folder();
    git2::Repository::init(&dir).unwrap();
    mgr.add_project(dir.to_str().unwrap(), Some("Novo".into())).unwrap();
    let reply = mgr.assistant_call(chat.id, "task_delegate", &json!({ "project": "Novo", "prompt": "Crie o README" })).await.unwrap();
    let created: Uuid = parsed(&reply)["id"].as_str().unwrap().parse().unwrap();
    assert!(!settled(&mgr, created).await.spec.isolated);
    let asked = mgr.assistant_call(chat.id, "task_delegate", &json!({ "project": "Novo", "prompt": "Crie o README", "isolated": true })).await.unwrap_err();
    assert!(asked.to_string().contains("commits"), "{asked}");
}

/// Num projeto que é subpasta de um repositório a worktree cabe; fora de um, a pedida é recusada em vez de sumir.
#[tokio::test]
async fn delegar_isolado_numa_subpasta_do_repositorio_abre_a_worktree() {
    let mgr = manager(Limits::default());
    let chat = conversation(&mgr, None).await;
    let sub = repo().join("app");
    std::fs::create_dir_all(&sub).unwrap();
    mgr.add_project(sub.to_str().unwrap(), Some("Sub".into())).unwrap();
    for args in [json!({ "project": "Sub", "prompt": "Mude o README", "isolated": true }), json!({ "project": "Sub", "prompt": "Mude o README" })] {
        let reply = mgr.assistant_call(chat.id, "task_delegate", &args).await.unwrap();
        let task = settled(&mgr, parsed(&reply)["id"].as_str().unwrap().parse().unwrap()).await;
        assert!(task.spec.isolated && task.worktree.is_some(), "{args}: {reply}");
    }

    mgr.add_project(folder().to_str().unwrap(), Some("Solto".into())).unwrap();
    let asked = mgr.assistant_call(chat.id, "task_delegate", &json!({ "project": "Solto", "prompt": "Anote", "isolated": true })).await.unwrap_err();
    assert!(asked.to_string().contains("repositório git"), "{asked}");
    assert!(mgr.assistant_call(chat.id, "task_delegate", &json!({ "project": "Solto", "prompt": "Anote" })).await.is_ok(), "o padrão cede");
}

/// O fim com pergunta aparece nas duas leituras; a tarefa que só terminou não ganha campo nenhum.
#[tokio::test]
async fn conversas_mostram_a_tarefa_que_espera_uma_resposta() {
    for (reply, asking) in [("Pergunta: uso o banco novo?", Some(json!(true))), ("Certo.", None)] {
        let mgr = answering(Limits::default(), reply);
        let chat = conversation(&mgr, None).await;
        let task = settled(&mgr, mgr.submit(spec(&folder(), "migre")).unwrap().id).await;
        let list = parsed(&mgr.assistant_call(chat.id, "conversations", &json!({})).await.unwrap());
        let row = list.as_array().unwrap().iter().find(|r| r["id"] == json!(task.id)).unwrap();
        let detail = parsed(&mgr.assistant_call(chat.id, "conversation", &json!({ "id": task.id })).await.unwrap());
        for found in [row, &detail] {
            assert_eq!(found.get("asking").cloned(), asking, "{found}");
            assert!(found.get("waiting").is_none() && found.get("failure").is_none(), "{found}");
        }
    }
}

#[tokio::test]
async fn bots_dizem_se_estao_pausados_e_os_tipos_de_gatilho() {
    use av_core::bots::BotInput;
    let mgr = manager(Limits::default());
    let chat = conversation(&mgr, None).await;
    let input = |value: Value| -> BotInput { serde_json::from_value(value).unwrap() };
    mgr.save_bot(None, input(json!({ "name": "Quieto", "instructions": "Espere." }))).unwrap();
    mgr.save_bot(None, input(json!({
        "name": "Vigia", "instructions": "Veja as falhas.", "paused": true,
        "triggers": [{ "event": "task_failed", "action": "run" }, { "event": "work_item_added", "action": "run", "enabled": false }],
    }))).unwrap();
    let bots = parsed(&mgr.assistant_call(chat.id, "bots", &json!({})).await.unwrap());
    let bot = |name: &str| bots.as_array().unwrap().iter().find(|b| b["name"] == name).unwrap().clone();
    assert_eq!((&bot("Quieto")["paused"], &bot("Quieto")["triggers"]), (&json!(false), &json!([])));
    assert_eq!(bot("Vigia")["paused"], json!(true));
    assert_eq!(bot("Vigia")["triggers"], json!([{ "event": "task_failed", "enabled": true }, { "event": "work_item_added", "enabled": false }]));
}

#[tokio::test]
async fn o_assistente_le_servicos_bots_agendamentos_e_integracoes() {
    let mgr = manager(Limits::default());
    mgr.providers().set_host(std::sync::Arc::new(provider::Fake::new()));
    let chat = conversation(&mgr, None).await;
    let project = mgr.add_project(folder().to_str().unwrap(), Some("App".into())).unwrap();
    for tool in ["list_services", "bots", "schedules"] {
        let listed = parsed(&mgr.assistant_call(chat.id, tool, &json!({})).await.unwrap());
        assert!(listed.is_array(), "{tool}: {listed}");
    }
    // As integrações dizem os provedores e o que cada um atende; com o projeto, as fontes dele.
    let all = parsed(&mgr.assistant_call(chat.id, "integrations", &json!({})).await.unwrap());
    let names: Vec<&str> = all["providers"].as_array().unwrap().iter().filter_map(|p| p["provider"].as_str()).collect();
    assert_eq!((names, &all["sources"]), (vec!["github", "azure_devops"], &json!(null)), "{all}");
    let scoped = parsed(&mgr.assistant_call(chat.id, "integrations", &json!({ "project": project.id })).await.unwrap());
    assert!(scoped["sources"].is_array() && scoped["project"] == json!("App"), "{scoped}");
    // Item de trabalho pede o projeto e uma fonte que exista.
    let missing = mgr.assistant_call(chat.id, "work_items", &json!({ "provider": "github" })).await.unwrap_err();
    assert!(missing.to_string().contains("diga o projeto"), "{missing}");
    // Quem não é a conversa não lê.
    let plain = settled(&mgr, mgr.submit(spec(&folder(), "comum")).unwrap().id).await;
    assert!(mgr.assistant_call(plain.id, "integrations", &json!({})).await.is_err());
}

#[tokio::test]
async fn a_conversa_do_assistente_roda_com_a_autonomia_do_nivel() {
    let mgr = manager(Limits::default());
    // No total (o padrão) ela executa direto, mesmo que o cliente ou o preset peçam só leitura.
    let chat = conversation(&mgr, None).await;
    assert_eq!(chat.spec.autonomy, Autonomy::Full);
    // Em perguntar, só lê; e a mudança de nível vale do turno seguinte em diante, nos dois sentidos.
    let asking = conversation(&mgr, Some("ask")).await;
    assert_eq!(asking.spec.autonomy, Autonomy::ReadOnly);
    mgr.set_assistant_conversation_level(chat.id, Some(AssistantLevel::Ask)).unwrap();
    mgr.send_message(chat.id, "e agora?".into()).unwrap();
    assert_eq!(settled(&mgr, chat.id).await.spec.autonomy, Autonomy::ReadOnly);
    mgr.set_assistant_conversation_level(chat.id, None).unwrap();
    mgr.send_message(chat.id, "de novo".into()).unwrap();
    assert_eq!(settled(&mgr, chat.id).await.spec.autonomy, Autonomy::Full);
    // Um chat comum não ganha nada com isso.
    let plain = settled(&mgr, mgr.submit(spec(&folder(), "comum")).unwrap().id).await;
    assert_ne!(plain.spec.autonomy, Autonomy::Full);

    // O `@assistente` não passa da autonomia da conversa que o chamou.
    let app = mgr.add_project(folder().to_str().unwrap(), Some("App".into())).unwrap();
    let caller = settled(&mgr, mgr.submit(serde_json::from_value(json!({ "agent": "claude_code", "prompt": "oi", "cwd": app.path, "autonomy": "full", "chat": true })).unwrap()).unwrap().id).await;
    let scoped = settled(&mgr, mgr.assistant_ask(caller.id, "veja as tarefas", Vec::new()).unwrap().id).await;
    assert_eq!(scoped.spec.autonomy, Autonomy::Full);
}

#[tokio::test]
async fn coordenadora_do_assistente_exige_aprovacao_e_devolve_a_retomada() {
    use av_core::work::{WorkAction, WorkFields, WorkKind};
    let mgr = manager(Limits::default());
    let chat = conversation(&mgr, None).await;
    let project = mgr.add_project(folder().to_str().unwrap(), None).unwrap().id;
    let create = |kind, title: &str, parent_id, dependencies| mgr.create_work_item(project, kind, WorkFields {
        title: title.into(), parent_id, dependencies, ..Default::default()
    }).unwrap().id;
    let feature = create(WorkKind::Feature, "Login", None, vec![]);
    let a = create(WorkKind::Task, "API", Some(feature), vec![]);
    let b = create(WorkKind::Task, "Tela", Some(feature), vec![a]);
    let args = |work_id| json!({ "project": project, "prompt": "Coordene", "work_id": work_id });
    assert!(mgr.assistant_call(chat.id, "task_delegate", &args(b)).await.is_err());
    let reply = mgr.assistant_call(chat.id, "task_delegate", &args(feature)).await.unwrap();
    assert!(reply.starts_with("pendente"), "{reply}");
    assert!(mgr.work_item(project, feature).unwrap().execution_id.is_none());
    let action = mgr.assistant_actions(chat.id).unwrap().remove(0);
    let result = mgr.assistant_decide(chat.id, action.id, true).await.unwrap();
    assert_eq!(result.state, ActionState::Done, "{result:?}");
    let lead = mgr.work_item(project, feature).unwrap().execution_id.unwrap();
    let first = settled(&mgr, lead).await;
    assert_eq!(first.parent_id, Some(chat.id));
    assert!(!Manager::uses_assistant_tools(&first));
    mgr.transition_work_item(project, a, WorkAction::Accept, false).unwrap();
    let next = settled(&mgr, lead).await;
    assert_eq!(next.turns, 2);
    assert!(serde_json::to_string(&mgr.events(lead, None).unwrap()).unwrap().contains(&b.to_string()));
    assert_eq!(mgr.deliveries(chat.id).unwrap().iter().filter(|d| d.child == lead).count(), 2);
}

#[tokio::test]
async fn coordenadora_que_parou_perguntando_e_retomada_pelo_aceite() {
    use av_core::work::{WorkAction, WorkFields, WorkKind, WorkStatus};
    let mgr = answering(Limits::default(), "Pergunta: o usuário aceita a API?");
    let chat = conversation(&mgr, None).await;
    let project = mgr.add_project(folder().to_str().unwrap(), None).unwrap().id;
    let create = |kind, title: &str, parent_id, dependencies| mgr.create_work_item(project, kind, WorkFields {
        title: title.into(), parent_id, dependencies, ..Default::default()
    }).unwrap().id;
    let feature = create(WorkKind::Feature, "Login", None, vec![]);
    let a = create(WorkKind::Task, "API", Some(feature), vec![]);
    let b = create(WorkKind::Task, "Tela", Some(feature), vec![a]);
    mgr.assistant_call(chat.id, "task_delegate", &json!({ "project": project, "prompt": "Coordene", "work_id": feature })).await.unwrap();
    let action = mgr.assistant_actions(chat.id).unwrap().remove(0);
    mgr.assistant_decide(chat.id, action.id, true).await.unwrap();
    let lead = mgr.work_item(project, feature).unwrap().execution_id.unwrap();
    let first = settled(&mgr, lead).await;
    assert!(first.asking, "a coordenadora terminou perguntando");
    assert_eq!(mgr.work_item(project, feature).unwrap().status, WorkStatus::Waiting);
    mgr.transition_work_item(project, a, WorkAction::Accept, false).unwrap();
    let next = settled(&mgr, lead).await;
    assert_eq!(next.turns, 2, "o aceite responde a pergunta e retoma a coordenação");
    let events = serde_json::to_string(&mgr.events(lead, None).unwrap()).unwrap();
    assert!(events.contains(&b.to_string()) && events.contains("uma pergunta que o usuário não respondeu"), "{events}");
    // O mesmo aceite não acorda duas vezes.
    mgr.transition_work_item(project, a, WorkAction::Accept, false).unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(settled(&mgr, lead).await.turns, 2);
}

#[tokio::test]
async fn reabrir_um_item_retoma_a_coordenadora_que_parou_perguntando() {
    use av_core::work::{WorkAction, WorkFields, WorkKind};
    for asks in [true, false] {
        let mgr = if asks { answering(Limits::default(), "Pergunta: pode reabrir a API?") } else { manager(Limits::default()) };
        let chat = conversation(&mgr, None).await;
        let project = mgr.add_project(folder().to_str().unwrap(), None).unwrap().id;
        let create = |kind, title: &str, parent_id, dependencies| mgr.create_work_item(project, kind, WorkFields {
            title: title.into(), parent_id, dependencies, ..Default::default()
        }).unwrap().id;
        let feature = create(WorkKind::Feature, "Login", None, vec![]);
        let a = create(WorkKind::Task, "API", Some(feature), vec![]);
        let _b = create(WorkKind::Task, "Tela", Some(feature), vec![a]);
        mgr.assistant_call(chat.id, "task_delegate", &json!({ "project": project, "prompt": "Coordene", "work_id": feature })).await.unwrap();
        let action = mgr.assistant_actions(chat.id).unwrap().remove(0);
        mgr.assistant_decide(chat.id, action.id, true).await.unwrap();
        let lead = mgr.work_item(project, feature).unwrap().execution_id.unwrap();
        settled(&mgr, lead).await;
        // O aceite libera a dependente e retoma a coordenação (turno 2).
        mgr.transition_work_item(project, a, WorkAction::Accept, false).unwrap();
        assert_eq!(settled(&mgr, lead).await.turns, 2);
        mgr.transition_work_item(project, a, WorkAction::Reopen, false).unwrap();
        tokio::time::sleep(Duration::from_millis(200)).await;
        let after = settled(&mgr, lead).await;
        let events = serde_json::to_string(&mgr.events(lead, None).unwrap()).unwrap();
        if asks {
            assert_eq!(after.turns, 3, "reabrir responde a pergunta e retoma a coordenação");
            assert!(events.contains("O usuário reabriu a tarefa") && events.contains(&a.to_string()), "{events}");
        } else {
            // Sem pergunta aberta, reabrir não gasta um turno.
            assert_eq!(after.turns, 2);
            assert!(!events.contains("O usuário reabriu a tarefa"), "{events}");
        }
    }
}

#[tokio::test]
async fn coordenadora_recusa_aprovacao_de_plano_que_mudou() {
    use av_core::work::{WorkFields, WorkKind};
    let mgr = manager(Limits::default());
    let chat = conversation(&mgr, None).await;
    let project = mgr.add_project(folder().to_str().unwrap(), None).unwrap().id;
    let feature = mgr.create_work_item(project, WorkKind::Feature, WorkFields {
        title: "Feature".into(), ..Default::default()
    }).unwrap().id;
    let child = mgr.create_work_item(project, WorkKind::Task, WorkFields {
        title: "Original".into(), parent_id: Some(feature), ..Default::default()
    }).unwrap();
    mgr.assistant_call(chat.id, "task_delegate", &json!({
        "project": project, "prompt": "Coordene", "work_id": feature
    })).await.unwrap();
    let pending = mgr.assistant_actions(chat.id).unwrap().remove(0);
    mgr.update_work_item(project, child.id, WorkFields { title: "Novo escopo".into(), ..child.fields }).unwrap();
    let action = mgr.assistant_decide(chat.id, pending.id, true).await.unwrap();
    assert_eq!(action.state, ActionState::Failed);
    assert!(mgr.work_item(project, feature).unwrap().execution_id.is_none());
}

#[tokio::test]
async fn aprovacao_e_recusada_quando_os_limites_de_subtarefas_mudaram_depois_da_previa() {
    use av_core::work::{WorkFields, WorkKind};
    let mgr = manager(Limits { max_active: 4, ..Limits::default() });
    let chat = conversation(&mgr, None).await;
    let project = mgr.add_project(folder().to_str().unwrap(), None).unwrap().id;
    let feature = mgr.create_work_item(project, WorkKind::Feature, WorkFields { title: "Feature".into(), ..Default::default() }).unwrap().id;
    mgr.create_work_item(project, WorkKind::Task, WorkFields { title: "Tarefa".into(), parent_id: Some(feature), ..Default::default() }).unwrap();
    for (change, why) in [(json!({ "max_active": 6 }), "mudou de 4 para 6"), (json!({ "max_active": null, "max_depth": 1 }), "dois níveis")] {
        mgr.assistant_call(chat.id, "task_delegate", &json!({ "project": project, "prompt": "Coordene", "work_id": feature })).await.unwrap();
        let pending = mgr.assistant_actions(chat.id).unwrap().into_iter().find(|a| a.state == ActionState::Pending).unwrap();
        // O caso dos níveis parte da mesma prévia de 4 simultâneas.
        mgr.set_subtask_limits(serde_json::from_value(change).unwrap()).unwrap();
        let action = mgr.assistant_decide(chat.id, pending.id, true).await.unwrap();
        assert_eq!(action.state, ActionState::Failed);
        assert!(serde_json::to_string(&action).unwrap().contains(why), "{action:?}");
        assert!(mgr.work_item(project, feature).unwrap().execution_id.is_none());
        mgr.set_subtask_limits(serde_json::from_value(json!({ "max_active": null, "max_depth": null })).unwrap()).unwrap();
        settled(&mgr, chat.id).await;
    }
}

fn pedido_de_plano(project: Uuid) -> Value {
    let draft = json!({
        "kind":"feature", "title":"Login", "criteria":["Sessão válida"],
        "children":[
            {"kind":"task","title":"API","criteria":["Autentica"], "review_required":true},
            {"kind":"task","title":"Tela","criteria":["Mostra erros"]},
            {"kind":"task","title":"Integrar","dependencies":["API","Tela"],"criteria":["Login completo"]}
        ]
    });
    json!({"project":project, "prompt":"Coordene o login", "plan":draft.to_string()})
}

#[tokio::test]
async fn plano_do_chat_so_grava_apos_aprovacao_e_retoma_com_dependencias_aceitas() {
    use av_core::work::WorkAction;
    let mgr = manager(Limits::default());
    let chat = conversation(&mgr, None).await;
    let p = mgr.add_project(folder().to_str().unwrap(), None).unwrap().id;
    let args = pedido_de_plano(p);
    let propose = || mgr.assistant_call(chat.id, "task_delegate", &args);
    assert!(propose().await.unwrap().starts_with("pendente"));
    assert!(propose().await.is_err());
    assert!(mgr.work_items(p).unwrap().is_empty());
    let pending = || mgr.assistant_actions(chat.id).unwrap().into_iter().find(|a| a.state == ActionState::Pending).unwrap();
    mgr.assistant_decide(chat.id, pending().id, false).await.unwrap();
    assert!(mgr.work_items(p).unwrap().is_empty());
    settled(&mgr, chat.id).await;
    propose().await.unwrap();
    let proposal = pending();
    assert_eq!(proposal.arguments["supervision"]["retries"], 1);
    assert_eq!(proposal.arguments["supervision"]["corrections"], 2);
    assert_eq!(proposal.arguments["plan"][3]["dependencies"][0], proposal.arguments["plan"][1]["id"]);
    let done = mgr.assistant_decide(chat.id, proposal.id, true).await.unwrap();
    assert_eq!(done.state, ActionState::Done, "{done:?}");
    assert!(mgr.assistant_decide(chat.id, proposal.id, true).await.is_err());
    let items = mgr.work_items(p).unwrap();
    assert_eq!(items.len(), 4);
    let lead = items[0].execution_id.unwrap();
    assert_eq!(settled(&mgr, lead).await.turns, 1);
    assert!(items[1].fields.review_required);
    assert_eq!(items[3].fields.dependencies, [items[1].id, items[2].id]);
    mgr.transition_work_item(p, items[1].id, WorkAction::Accept, false).unwrap();
    assert_eq!(mgr.get_task(lead).unwrap().turns, 1);
    mgr.transition_work_item(p, items[2].id, WorkAction::Accept, false).unwrap();
    assert_eq!(settled(&mgr, lead).await.turns, 2);
    // O estado do plano leva os desfechos registrados das tarefas, para a linha do tempo.
    let outcomes = mgr.plan_state(lead).unwrap()["outcomes"].as_array().unwrap().clone();
    let accepted: Vec<_> = outcomes.iter().filter(|o| o["event"] == "accepted").map(|o| o["item"].as_str().unwrap().to_owned()).collect();
    assert_eq!(accepted, [items[1].id.to_string(), items[2].id.to_string()], "{outcomes:?}");
    assert!(outcomes.iter().all(|o| o["event"] != "attempt"));
    assert!(propose().await.is_err());
    assert_eq!(mgr.work_items(p).unwrap().len(), 4);
}

#[tokio::test]
async fn plano_do_chat_recusa_ciclos_duplicatas_hierarquia_invalida_e_outro_projeto() {
    use av_core::work::{WorkKind, WorkFields};
    let mgr = manager(Limits::default());
    let chat = conversation(&mgr, None).await;
    let p = mgr.add_project(folder().to_str().unwrap(), None).unwrap().id;
    let other = mgr.add_project(folder().to_str().unwrap(), None).unwrap().id;
    let foreign = mgr.create_work_item(other, WorkKind::Task, WorkFields { title:"Externa".into(), ..Default::default() }).unwrap();
    let mut args = pedido_de_plano(p);
    let original: Value = serde_json::from_str(args["plan"].as_str().unwrap()).unwrap();
    for (key,value) in [("dependencies",json!(["Integrar"])), ("dependencies",json!([foreign.id])),
        ("title",json!(" tela ")), ("kind",json!("feature")), ("criteria",json!([]))] {
        let mut draft = original.clone();
        draft["children"][0][key] = value;
        args["plan"] = json!(draft.to_string());
        assert!(mgr.assistant_call(chat.id, "task_delegate", &args).await.is_err(), "{key}");
    }
    assert!(mgr.assistant_actions(chat.id).unwrap().is_empty());
    assert!(mgr.work_items(p).unwrap().is_empty());
}

#[tokio::test]
async fn editar_um_item_da_proposta_nao_mexe_nos_outros_e_vale_na_aprovacao() {
    use av_core::assistant::PlanEdit;
    use av_core::work::{WorkFields, WorkKind};
    let mgr = manager(Limits::default());
    let chat = conversation(&mgr, None).await;
    let p = mgr.add_project(folder().to_str().unwrap(), None).unwrap().id;
    let outside = mgr.create_work_item(p, WorkKind::Task, WorkFields { title: "Banco".into(), ..Default::default() }).unwrap();
    mgr.assistant_call(chat.id, "task_delegate", &pedido_de_plano(p)).await.unwrap();
    let first = mgr.assistant_actions(chat.id).unwrap().remove(0);
    let id = |n: usize| -> Uuid { first.arguments["plan"][n]["id"].as_str().unwrap().parse().unwrap() };
    let edit = |version, title: &str, dependencies: Vec<Uuid>| PlanEdit {
        version, title: title.into(), description: "Com captcha".into(), criteria: vec!["Bloqueia robôs".into()],
        dependencies, review_required: true, integration_required: false,
    };

    // O que não passa na conferência não muda nada: título repetido, sem critério, ciclo e item de fora.
    assert!(mgr.assistant_edit_plan(chat.id, first.id, id(2), edit(0, " api ", vec![])).is_err());
    assert!(mgr.assistant_edit_plan(chat.id, first.id, id(2), PlanEdit { criteria: vec![], ..edit(0, "Tela", vec![]) }).is_err());
    assert!(mgr.assistant_edit_plan(chat.id, first.id, id(2), edit(0, "Tela", vec![id(3)])).is_err());
    assert!(mgr.assistant_edit_plan(chat.id, first.id, Uuid::new_v4(), edit(0, "Outra", vec![])).is_err());
    assert_eq!(mgr.assistant_actions(chat.id).unwrap()[0], first);

    let changed = mgr.assistant_edit_plan(chat.id, first.id, id(2), edit(0, "Tela com captcha", vec![outside.id])).unwrap();
    for n in [0, 1, 3] {
        assert_eq!(changed.arguments["plan"][n], first.arguments["plan"][n], "o item {n} fica idêntico");
    }
    let item = &changed.arguments["plan"][2];
    assert_eq!((item["title"].as_str(), &item["parent_id"]), (Some("Tela com captcha"), &json!(id(0))));
    assert_eq!(changed.arguments["edited"][id(2).to_string()]["title"], "Tela", "o antes fica guardado");
    assert_eq!(changed.arguments["refs"], json!([[outside.id, outside.revision]]));
    for field in ["prompt", "agent", "autonomy", "isolated", "supervision"] {
        assert_eq!(changed.arguments[field], first.arguments[field], "{field}");
    }

    // Quem ficou com a versão antiga na tela não edita nem aprova, e o pedido segue pendente.
    assert!(mgr.assistant_edit_plan(chat.id, first.id, id(1), edit(0, "API", vec![])).is_err());
    assert!(mgr.assistant_decide_version(chat.id, first.id, true, Some(0)).await.is_err());
    assert_eq!(mgr.assistant_actions(chat.id).unwrap()[0].state, ActionState::Pending);

    // Voltar ao original tira a marca, sem deixar referência sobrando.
    let restored = PlanEdit { version: 1, title: "Tela".into(), description: String::new(), criteria: vec!["Mostra erros".into()],
        dependencies: vec![], review_required: false, integration_required: false };
    let restored = mgr.assistant_edit_plan(chat.id, first.id, id(2), restored).unwrap();
    assert_eq!((&restored.arguments["plan"], &restored.arguments["edited"], &restored.arguments["refs"]),
        (&first.arguments["plan"], &json!({}), &json!([])));

    // O título do objetivo muda também no resumo, e é o plano editado que vai para o backlog.
    let root = mgr.assistant_edit_plan(chat.id, first.id, id(0), edit(2, "Login seguro", vec![])).unwrap();
    assert!(root.summary.contains("Login seguro"), "{}", root.summary);
    mgr.assistant_edit_plan(chat.id, first.id, id(2), edit(3, "Tela com captcha", vec![])).unwrap();
    let done = mgr.assistant_decide_version(chat.id, first.id, true, Some(4)).await.unwrap();
    assert_eq!(done.state, ActionState::Done, "{done:?}");
    let items = mgr.work_items(p).unwrap();
    let saved = |id: Uuid| items.iter().find(|i| i.id == id).unwrap();
    assert_eq!((saved(id(0)).fields.title.as_str(), saved(id(2)).fields.title.as_str()), ("Login seguro", "Tela com captcha"));
    assert_eq!(saved(id(2)).fields.criteria, ["Bloqueia robôs"]);
    let lead = mgr.get_task(saved(id(0)).execution_id.unwrap()).unwrap();
    assert!(lead.spec.prompt.contains("Itens alterados ou novos: Login seguro; Tela com captcha."), "{}", lead.spec.prompt);
    // A mensagem entra na conversa depois da resposta: com a máquina cheia, um instante mais tarde.
    let mut events = String::new();
    for _ in 0..200 {
        events = serde_json::to_string(&mgr.events(chat.id, None).unwrap()).unwrap();
        if events.contains("Vale o texto dele") {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    assert!(events.contains("Vale o texto dele") && events.contains("Com captcha"), "o assistente fica sabendo: {events}");
    // Respondida, a proposta não muda mais.
    assert!(mgr.assistant_edit_plan(chat.id, first.id, id(1), edit(4, "API", vec![])).is_err());
}

/// O fim de um pedido chega mesmo com a conversa no meio de um turno: espera na fila e sai quando o turno acaba.
/// Sem isso, a entrega de uma tarefa delegada que chega antes ocupa a conversa e o aviso se perde.
#[tokio::test]
async fn o_fim_do_pedido_espera_na_fila_quando_a_conversa_esta_ocupada() {
    let dir = folder();
    let slow = dir.join("lento");
    // Com o arquivo `lento` na pasta, a CLI falsa segura o turno aberto.
    let claude = av_fake_cli::sh(
        &dir.join("claude"),
        &format!(
            r#"echo '{{"type":"system","subtype":"init","session_id":"sessao","model":"fake"}}'
while [ -f '{}' ]; do sleep 0.1; done
echo '{{"type":"result","subtype":"success","result":"Certo."}}'"#,
            av_fake_cli::sh_path(&slow)
        ),
    );
    let mgr = Manager::with_limits(Store::in_memory().unwrap(), HashMap::from([(AgentKind::ClaudeCode, claude)]), Limits::default()).unwrap();
    mgr.set_assistant_level(AssistantLevel::Ask).unwrap();
    let chat = conversation(&mgr, None).await;
    mgr.assistant_call(chat.id, "project_add", &json!({ "path": folder() })).await.unwrap();
    let action = mgr.assistant_actions(chat.id).unwrap()[0].id;

    std::fs::write(&slow, "").unwrap();
    mgr.send_message_with(chat.id, "espere um pouco".into(), av_core::MessageOptions::default()).unwrap();
    assert!(!mgr.get_task(chat.id).unwrap().status.is_idle(), "o turno está aberto");
    let denied = mgr.assistant_decide(chat.id, action, false).await.unwrap();
    assert_eq!(denied.state, ActionState::Denied);
    let waiting = mgr.get_task(chat.id).unwrap();
    assert_eq!(waiting.queue.len(), 1, "o aviso espera a vez: {:?}", waiting.queue);
    assert!(waiting.queue[0].text.contains("O usuário recusou"), "{}", waiting.queue[0].text);

    std::fs::remove_file(&slow).unwrap();
    let mut events = String::new();
    for _ in 0..400 {
        events = serde_json::to_string(&mgr.events(chat.id, None).unwrap()).unwrap();
        if events.contains("O usuário recusou") && mgr.get_task(chat.id).unwrap().status.is_settled() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert!(events.contains("O usuário recusou"), "o assistente fica sabendo: {events}");
    let told = mgr.get_task(chat.id).unwrap();
    assert!(told.queue.is_empty(), "a fila esvazia: {:?}", told.queue);
    assert_eq!(told.turns, 3, "o aviso abre um turno próprio, depois do que estava aberto");
}

#[tokio::test]
async fn o_assistente_revisa_so_o_que_o_usuario_nao_aceitou() {
    use av_core::assistant::PlanEdit;
    let mgr = manager(Limits::default());
    // Rever a proposta vale também no nível perguntar: o pedido segue esperando o clique.
    let chat = conversation(&mgr, Some("ask")).await;
    let p = mgr.add_project(folder().to_str().unwrap(), None).unwrap().id;
    let revise = |changes: Value| {
        let (mgr, chat) = (mgr.clone(), chat.id);
        async move { mgr.assistant_call(chat, "plan_revise", &json!({ "changes": changes.to_string() })).await }
    };
    assert!(revise(json!({ "remove": ["API"] })).await.is_err(), "sem proposta não há o que rever");
    mgr.assistant_call(chat.id, "task_delegate", &pedido_de_plano(p)).await.unwrap();
    let proposal = || mgr.assistant_actions(chat.id).unwrap().remove(0);
    let first = proposal();
    let id = |n: usize| -> Uuid { first.arguments["plan"][n]["id"].as_str().unwrap().parse().unwrap() };
    let (api, tela, integrar) = (id(1), id(2), id(3));

    // Aceitar não executa nem sobe a versão; a versão que não é a da tela é recusada.
    assert!(mgr.assistant_accept_item(chat.id, first.id, api, 9, true).is_err());
    assert!(mgr.assistant_accept_item(chat.id, first.id, Uuid::new_v4(), 0, true).is_err());
    let accepted = mgr.assistant_accept_item(chat.id, first.id, api, 0, true).unwrap();
    assert_eq!((&accepted.arguments["accepted"], &accepted.arguments["plan"]), (&json!([api]), &first.arguments["plan"]));
    assert_eq!(accepted.state, ActionState::Pending);
    let seen = parsed(&mgr.assistant_call(chat.id, "plan_proposal", &json!({})).await.unwrap());
    let flags: Vec<bool> = seen[0]["items"].as_array().unwrap().iter().map(|i| i["accepted"].as_bool().unwrap()).collect();
    assert_eq!(flags, [false, true, false, false]);

    // O aceito não muda, não sai e não perde aquilo de que depende; nada fica pela metade.
    let before = proposal();
    for wrong in [
        json!({ "update": [{ "item": "API", "title": "Outra" }] }),
        json!({ "update": [{ "item": "Tela", "title": "Tela nova" }, { "item": api, "criteria": ["Outro"] }] }),
        json!({ "remove": ["api"] }),
        json!({ "remove": ["Login"] }),
        json!({ "remove": ["Tela"] }),
        json!({ "update": [{ "item": "Tela", "dependencies": ["Integrar"] }] }),
        json!({ "update": [{ "item": "Tela", "criteria": [] }] }),
        json!({ "update": [{ "item": "Tela", "status": "accepted" }] }),
        json!({ "update": [{ "item": "Tela", "title": "Tela" }] }),
    ] {
        assert!(revise(wrong.clone()).await.is_err(), "{wrong}");
        assert_eq!(proposal(), before, "{wrong}");
    }

    // Muda o que não foi aceito, tira um item e acrescenta outro; o aceito fica idêntico.
    let result = parsed(&revise(json!({
        "update": [{ "item": "Integrar", "title": "Integrar tudo", "dependencies": ["API", "Captcha"] }],
        "remove": ["Tela"],
        "add": [{ "item": { "kind": "task", "title": "Captcha", "criteria": ["Bloqueia robôs"], "dependencies": ["API"] } }],
    })).await.unwrap());
    assert_eq!((&result["changed"], &result["removed"]), (&json!(["Integrar tudo", "Captcha"]), &json!(["Tela"])));
    let revised = proposal();
    let plan = revised.arguments["plan"].as_array().unwrap();
    assert_eq!((&plan[0], &plan[1]), (&first.arguments["plan"][0], &first.arguments["plan"][1]));
    let captcha = &plan[3]["id"];
    assert_eq!((plan.len(), &plan[2]["dependencies"], &plan[3]["parent_id"]), (4, &json!([api, captcha]), &json!(id(0))));
    assert_eq!(revised.arguments["revised"][integrar.to_string()]["title"], "Integrar", "o antes fica guardado");
    assert!(revised.arguments["revised"][captcha.as_str().unwrap()].is_null() && revised.arguments["revised"].get(tela.to_string()).is_none());
    assert_eq!((revised.id, revised.state, &revised.arguments["version"]), (first.id, ActionState::Pending, &json!(1)));

    // O que o usuário escreve conta como aceito, e desfazer o aceite devolve o item ao assistente.
    let edit = PlanEdit { version: 1, title: "Integrar com cuidado".into(), description: String::new(), criteria: vec!["Login completo".into()],
        dependencies: vec![api], review_required: false, integration_required: false };
    mgr.assistant_edit_plan(chat.id, first.id, integrar, edit).unwrap();
    assert!(revise(json!({ "update": [{ "item": integrar, "title": "Integrar" }] })).await.is_err());
    mgr.assistant_accept_item(chat.id, first.id, integrar, 2, false).unwrap();
    revise(json!({ "update": [{ "item": integrar, "title": "Integrar" }] })).await.unwrap();
    assert_eq!(proposal().arguments["edited"], json!({}), "o texto já não é do usuário");

    // Quem viu a proposta antes da revisão não a aprova, nem quem não diz o que viu.
    assert!(mgr.assistant_decide(chat.id, first.id, true).await.is_err());
    assert!(mgr.assistant_decide_version(chat.id, first.id, true, Some(1)).await.is_err());
    let done = mgr.assistant_decide_version(chat.id, first.id, true, Some(3)).await.unwrap();
    assert_eq!(done.state, ActionState::Done, "{done:?}");
    let items = mgr.work_items(p).unwrap();
    let mut titles: Vec<&str> = items.iter().map(|i| i.fields.title.as_str()).collect();
    titles.sort_unstable();
    assert_eq!(titles, ["API", "Captcha", "Integrar", "Login"]);
    let lead = mgr.get_task(items.iter().find(|i| i.id == id(0)).unwrap().execution_id.unwrap()).unwrap();
    assert!(lead.spec.prompt.contains("Itens alterados ou novos: Integrar; Captcha. Itens retirados: Tela."), "{}", lead.spec.prompt);
    assert!(revise(json!({ "remove": ["Captcha"] })).await.is_err(), "respondida, a proposta não muda");
}

#[tokio::test]
async fn conversas_unificam_chats_e_sessoes_sem_vazar_outro_projeto() {
    use av_core::assistant::{META_SCOPE, ROLE_SCOPED};
    let store = Store::in_memory().unwrap();
    let app = folder();
    let nested = app.join("site");
    std::fs::create_dir(&nested).unwrap();
    let project = Uuid::new_v4();
    let task = |cwd: &PathBuf, prompt: &str| -> Task {
        serde_json::from_value(json!({
            "id": Uuid::new_v4(), "agent": "claude_code", "prompt": prompt, "cwd": cwd,
            "chat": true, "status": "completed", "created_at": "2026-12-14T10:00:00Z"
        })).unwrap()
    };
    let mut caller = task(&app, "assistente");
    caller.meta.insert(META_ROLE.into(), ROLE_CONVERSATION.into());
    let mut chat = task(&app, "abacaxi chat");
    chat.session_id = Some("sessao".into());
    let other = task(&nested, "privado");
    let mut scoped = task(&app, "listar");
    scoped.parent_id = Some(chat.id);
    scoped.meta.insert(META_ROLE.into(), ROLE_SCOPED.into());
    scoped.meta.insert(META_SCOPE.into(), project.to_string());
    for t in [&caller, &chat, &other, &scoped] {
        store.save_task(t).unwrap();
    }
    store.append_event(&serde_json::from_value(json!({
        "task_id":chat.id, "seq":1, "ts":chat.created_at, "type":"user_message", "text":chat.spec.prompt
    })).unwrap()).unwrap();
    store.insert_project(&serde_json::from_value(json!({
        "id":project, "name":"App", "path":app, "created_at":chat.created_at
    })).unwrap()).unwrap();
    let mgr = Manager::with_binaries(store, HashMap::new()).unwrap();
    let home = folder();
    mgr.set_session_homes(av_core::sessions::Homes {
        claude: vec![home.join("claude")], codex: home.join("codex"), omp: home.join("omp"), agy: home.join("agy"),
    });
    mgr.add_project(nested.to_str().unwrap(), Some("Site".into())).unwrap();
    for (cwd, sid) in [(&app, "local"), (&app, "sessao"), (&nested, "secreta")] {
        let encoded: String = cwd.to_str().unwrap().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
        let dir = home.join("claude").join("projects").join(encoded);
        std::fs::create_dir_all(&dir).unwrap();
        let user = json!({"type":"user","sessionId":sid,"cwd":cwd,"message":{"role":"user","content":"abacaxi local"}});
        let answer = json!({"type":"assistant","sessionId":sid,"cwd":cwd,"message":{"role":"assistant","content":[
            {"type":"tool_use","name":"Read","id":"t","input":{}},{"type":"text","text":"resposta final"}
        ]}});
        std::fs::write(dir.join(format!("{sid}.jsonl")), format!("{user}\n{answer}\n")).unwrap();
    }
    let list = parsed(&mgr.assistant_call(caller.id, "conversations", &json!({
        "project":"App","search":"abacaxi","agent":"claude"
    })).await.unwrap());
    let rows = list.as_array().unwrap();
    assert_eq!(rows.len(), 2, "{list}");
    assert!(rows.iter().any(|r| r["id"] == json!(chat.id) && r["type"] == "chat"));
    let only_history = parsed(&mgr.assistant_call(caller.id, "conversations", &json!({
        "project":"App", "search":"resposta final"
    })).await.unwrap());
    assert_eq!(only_history.as_array().unwrap().len(), 2, "{only_history}");
    let single = parsed(&mgr.assistant_call(caller.id, "conversations", &json!({
        "type":"chat", "project":"App", "status":"completed", "agent":"claude", "search":"abacaxi", "limit":1
    })).await.unwrap());
    assert_eq!(single[0]["id"], json!(chat.id));
    for filter in [json!({"active":true}), json!({"agent":"codex"}), json!({"type":"task"})] {
        let none = parsed(&mgr.assistant_call(caller.id, "conversations", &filter).await.unwrap());
        assert_eq!(none, json!([]), "{filter}");
    }
    let sid = "session:claude_code:local";
    let summary = parsed(&mgr.assistant_call(caller.id, "conversation", &json!({"id":sid})).await.unwrap());
    assert_eq!(summary["project"], "App");
    assert!(summary.get("events").is_none());
    assert!(rows.iter().any(|r| r["id"] == sid && r["type"] == "session"));
    let all = parsed(&mgr.assistant_call(caller.id, "conversations", &json!({"type":"session","project":"App"})).await.unwrap());
    assert_eq!(all.as_array().unwrap().len(), 2, "{all}");
    for (mode, count) in [("messages",2),("full",3)] {
        let result = parsed(&mgr.assistant_call(caller.id, "conversation", &json!({"id":sid,"mode":mode})).await.unwrap());
        assert_eq!(result["events"].as_array().unwrap().len(), count, "{result}");
        assert_eq!(result["events"][count-1]["text"], "resposta final");
    }
    let detail = parsed(&mgr.assistant_call(caller.id, "conversation", &json!({"id":chat.id,"mode":"messages"})).await.unwrap());
    assert_eq!(detail["events"][0]["text"], "abacaxi chat", "{detail}");
    let tail = parsed(&mgr.assistant_call(caller.id, "conversation", &json!({"id":sid,"mode":"messages","limit":1})).await.unwrap());
    assert_eq!(tail["events"][0]["text"], "resposta final");
    assert_eq!(tail["has_more"], true);
    let visible = parsed(&mgr.assistant_call(scoped.id,"conversations",&json!({})).await.unwrap());
    assert!(visible.as_array().unwrap().iter().all(|r| r["project"] == "App"), "{visible}");
    for id in [other.id.to_string(), "session:claude_code:secreta".into()] {
        assert!(mgr.assistant_call(scoped.id,"conversation",&json!({"id":id,"mode":"full"})).await.is_err());
    }
    for (tool, args) in [
        ("tasks", json!({})), ("task", json!({"id":chat.id})),
        ("conversations", json!({"project":"Site"})), ("conversations", json!({"type":"outro"})),
        ("conversation", json!({"id":sid,"mode":"inválido"})), ("conversation", json!({"id":sid,"limit":0})),
    ] {
        assert!(mgr.assistant_call(scoped.id,tool,&args).await.is_err(), "{tool} {args}");
    }
}

/// Um assistente cuja CLI muda um arquivo, com uma tarefa isolada delegada por ele num repositório do GitHub.
async fn with_isolated_task(fake: &provider::Fake, level: Option<&str>) -> (Manager, Task, Task) {
    let claude = av_fake_cli::sh(&folder().join("claude"), r#"echo "linha" >> NOTAS.md
echo '{"type":"system","subtype":"init","session_id":"sessao","model":"fake"}'
echo '{"type":"result","subtype":"success","result":"Feito."}'"#);
    let mgr = Manager::with_binaries(Store::in_memory().unwrap(), HashMap::from([(AgentKind::ClaudeCode, claude)])).unwrap();
    mgr.providers().set_host(std::sync::Arc::new(fake.clone()));
    let chat = conversation(&mgr, None).await;
    let dir = repo();
    git2::Repository::open(&dir).unwrap().remote("origin", "git@github.com:acme/app.git").unwrap();
    mgr.add_project(dir.to_str().unwrap(), Some("App".into())).unwrap();
    let reply = mgr.assistant_call(chat.id, "task_delegate", &json!({ "project": "App", "prompt": "Anote", "isolated": true })).await.unwrap();
    let task = settled(&mgr, parsed(&reply)["id"].as_str().unwrap().parse().unwrap()).await;
    assert!(task.has_open_worktree());
    for branch in [&task.worktree.as_ref().unwrap().branch, &av_core::task_pull::branch_name(&task)] {
        fake.respond(&format!("pulls/find {branch}"), json!({ "pulls": [] }));
    }
    fake.respond("pulls/publish", json!({ "number": 7, "commit": "a".repeat(40), "url": "https://x/" }));
    if let Some(level) = level {
        mgr.set_meta(chat.id, BTreeMap::from([(META_LEVEL.to_owned(), Some(level.to_owned()))]), None).unwrap();
    }
    (mgr, chat, task)
}

#[tokio::test]
async fn o_plugin_libera_o_pull_request_do_que_a_conversa_delegou() {
    let fake = provider::Fake::new();
    let (mgr, chat, task) = with_isolated_task(&fake, None).await;
    let ask = json!({ "id": task.id, "title": "fix: anota", "body": "## Resumo\n\nAnota." });
    let reply = parsed(&mgr.assistant_call(chat.id, "pull_publish", &ask).await.unwrap());
    assert_eq!((&reply["number"], &reply["pull_request"]), (&json!(7), &json!("https://github.com/acme/app/pull/7")));
    let sent = fake.last("pulls/publish");
    assert_eq!(sent["title"], "fix: anota");
    assert!(sent["body"].as_str().unwrap().starts_with("## Resumo\n\nAnota."), "{sent}");
    let done = mgr.assistant_actions(chat.id).unwrap().into_iter().find(|a| a.tool == "pull_publish").unwrap();
    assert_eq!((done.state, done.decided_by), (ActionState::Done, Some(DecidedBy::Level)), "fica no registro");

    // De outra conversa, o mesmo pedido espera o clique.
    let other = conversation(&mgr, None).await;
    let reply = mgr.assistant_call(other.id, "pull_publish", &json!({ "id": task.id })).await.unwrap();
    assert!(reply.starts_with("pendente") && reply.contains("não foi delegada"), "{reply}");
}

#[tokio::test]
async fn o_texto_aprovado_para_abrir_nao_troca_o_de_um_pr_que_abriu_nesse_meio_tempo() {
    let fake = provider::Fake::new();
    let (mgr, chat, task) = with_isolated_task(&fake, Some("ask")).await;
    mgr.assistant_call(chat.id, "pull_publish", &json!({ "id": task.id })).await.unwrap();
    let pending = mgr.assistant_actions(chat.id).unwrap().into_iter().find(|a| a.state == ActionState::Pending).unwrap();
    let opened = mgr.publish_task(task.id, false).await.unwrap().pull.unwrap();
    fake.clear_calls();
    assert_eq!(mgr.assistant_decide(chat.id, pending.id, true).await.unwrap().state, ActionState::Failed);
    assert!(fake.calls().is_empty(), "{:?}", fake.calls());

    // Com o PR aberto, o pedido diz só o que troca.
    let reply = mgr.assistant_call(chat.id, "pull_publish", &json!({ "id": task.id })).await.unwrap();
    assert!(reply.starts_with("pendente"), "{reply}");
    let pending = mgr.assistant_actions(chat.id).unwrap().into_iter().find(|a| a.state == ActionState::Pending).unwrap();
    assert_eq!((&pending.arguments["pull_number"], &pending.arguments["pull_title"], &pending.arguments["pull_body"]), (&json!(opened.number), &json!(null), &json!(null)));
    assert!(pending.summary.contains("#7"), "{}", pending.summary);
}

#[tokio::test]
async fn sem_a_liberacao_do_plugin_ou_no_nivel_perguntar_o_pull_request_espera_o_clique() {
    for (fake, level, why) in [
        (provider::Fake::new().asking_to_publish(), None, "plugin GitHub"),
        (provider::Fake::new(), Some("ask"), "nível do assistente"),
    ] {
        let (mgr, chat, task) = with_isolated_task(&fake, level).await;
        let reply = mgr.assistant_call(chat.id, "pull_publish", &json!({ "id": task.id, "title": "fix: anota" })).await.unwrap();
        assert!(reply.starts_with("pendente") && reply.contains(why), "{reply}");
        assert!(!fake.calls().iter().any(|c| c == "pulls/publish"));
        let pending = mgr.assistant_actions(chat.id).unwrap().into_iter().find(|a| a.state == ActionState::Pending).unwrap();
        // O cartão mostra o texto inteiro, e o clique publica esse mesmo texto.
        let args = &pending.arguments;
        assert_eq!((&args["pull_number"], &args["pull_title"]), (&json!(null), &json!("fix: anota")));
        assert!(args["pull_body"].as_str().unwrap().starts_with("## Resultado\n\nFeito."), "{args}");
        assert_eq!(mgr.assistant_decide(chat.id, pending.id, true).await.unwrap().state, ActionState::Done);
        let sent = fake.last("pulls/publish");
        assert_eq!(sent["title"], "fix: anota");
        assert_eq!(sent["body"].as_str().map(str::trim), args["pull_body"].as_str().map(str::trim));
    }
}

/// Quem roda os serviços no lugar do daemon: anota o que pediram.
#[derive(Default)]
struct Runner(std::sync::Mutex<Vec<String>>);

impl av_core::manager::ServiceRunner for Runner {
    fn call(&self, _: &Manager, _: Uuid, tool: &'static str, arguments: Value) -> av_core::manager::ServiceReply {
        self.0.lock().unwrap().push(format!("{tool} {}", arguments["name"].as_str().unwrap()));
        Box::pin(async move { if tool == "service_stop" { Err("não parou".to_owned()) } else { Ok("de pé na porta 8080".to_owned()) } })
    }

    fn state(&self, _: &Manager, _: &av_core::ServiceConfig) -> Value {
        json!({ "status": "parado" })
    }
}

/// O pedido pendente mais novo da conversa.
fn pending(mgr: &Manager, chat: Uuid) -> av_core::assistant::AssistantAction {
    mgr.assistant_actions(chat).unwrap().into_iter().rfind(|a| a.state == ActionState::Pending).unwrap()
}

#[tokio::test]
async fn o_servico_sobe_pelo_nivel_e_a_credencial_do_cofre_fica_com_o_usuario() {
    let mgr = manager(Limits::default());
    let runner = std::sync::Arc::new(Runner::default());
    let [app, site] = ["App", "Site"].map(|name| mgr.add_project(folder().to_str().unwrap(), Some(name.into())).unwrap());
    let service = |value: Value| serde_json::from_value(value).unwrap();
    mgr.create_service(app.id, service(json!({ "name": "API", "command": "x" }))).unwrap();
    mgr.create_service(app.id, service(json!({ "name": "Pagamentos", "command": "x", "vault_env": { "TOKEN": "prod" } }))).unwrap();
    for project in [app.id, site.id] {
        mgr.create_service(project, service(json!({ "name": "Web", "command": "x" }))).unwrap();
    }
    let chat = conversation(&mgr, None).await;
    let control = |name: &str, action: &str| json!({ "name": name, "action": action });
    assert!(mgr.assistant_call(chat.id, "service_control", &control("API", "start")).await.unwrap_err().to_string().contains("não está no ar"));
    mgr.set_service_runner(runner.clone());

    // No total, executa e fica no registro; o erro de quem roda volta como erro.
    assert_eq!(mgr.assistant_call(chat.id, "service_control", &control("api", "start")).await.unwrap(), "de pé na porta 8080");
    assert!(mgr.assistant_call(chat.id, "service_control", &control("API", "stop")).await.unwrap_err().to_string().contains("não parou"));
    let done = mgr.assistant_actions(chat.id).unwrap();
    assert_eq!((done[1].summary.as_str(), done[1].state), ("Subir o serviço API de App", ActionState::Done));
    assert_eq!((done[2].summary.as_str(), done[2].state), ("Parar o serviço API de App", ActionState::Failed));
    let listed = parsed(&mgr.assistant_call(chat.id, "list_services", &json!({ "project": "App" })).await.unwrap());
    assert_eq!(listed[0]["now"]["status"], "parado");
    assert!(mgr.assistant_call(chat.id, "service_output", &json!({ "name": "API", "lines": 20 })).await.is_ok());
    assert_eq!(*runner.0.lock().unwrap(), ["service_start API", "service_stop API", "service_logs API"]);

    // O que não dá para fazer é dito antes de virar pedido.
    for (args, says) in [
        (control("Pagamentos", "start"), "credenciais do cofre"),
        (control("Web", "start"), "mais de um projeto"),
        (control("Banco", "start"), "API (App)"),
        (control("API", "apagar"), "start, stop ou restart"),
    ] {
        let error = mgr.assistant_call(chat.id, "service_control", &args).await.unwrap_err().to_string();
        assert!(error.contains(says), "{args}: {error}");
    }

    // Em perguntar, nada sobe antes do clique.
    let careful = conversation(&mgr, Some("ask")).await;
    let args = json!({ "name": "Web", "project": "Site", "action": "restart" });
    assert!(mgr.assistant_call(careful.id, "service_control", &args).await.unwrap().starts_with("pendente"));
    assert_eq!(runner.0.lock().unwrap().len(), 3);
    let action = pending(&mgr, careful.id);
    assert_eq!((action.summary.as_str(), action.guarded), ("Reiniciar o serviço Web de Site", false));
    assert_eq!(mgr.assistant_decide(careful.id, action.id, true).await.unwrap().state, ActionState::Done);
    assert_eq!(runner.0.lock().unwrap().last().unwrap(), "service_restart Web");

    // Chamado de uma conversa do App, o serviço do Site pede o clique.
    let mother = mgr.submit(serde_json::from_value(json!({ "agent": "claude_code", "prompt": "oi", "cwd": app.path, "autonomy": "full", "chat": true })).unwrap()).unwrap();
    settled(&mgr, mother.id).await;
    let helper = mgr.assistant_ask(mother.id, "suba o site", Vec::new()).unwrap();
    settled(&mgr, helper.id).await;
    let reply = mgr.assistant_call(helper.id, "service_control", &json!({ "name": "Web", "project": "Site", "action": "start" })).await.unwrap();
    assert!(reply.contains("fora do projeto da conversa"), "{reply}");
}

#[tokio::test]
async fn o_workflow_roda_em_nome_da_conversa_e_so_a_execucao_dela_para_sem_clique() {
    use av_core::manager::{WorkflowOrigin, WorkflowRequest};
    let mgr = manager(Limits::default());
    mgr.set_workflows_dir(folder());
    let source = "version: 3\nname: revisar\ntitle: Revisão\ninputs: [{id: alvo, required: true}]\nsteps:\n  - {id: ok, type: confirm, message: \"Reviso {{ inputs.alvo }}?\"}\n";
    mgr.create_workflow("revisar", source).unwrap();
    let project = mgr.add_project(folder().to_str().unwrap(), Some("App".into())).unwrap();
    let chat = conversation(&mgr, None).await;

    let run = |inputs: Value| json!({ "workflow": "revisão", "project": "App", "inputs": inputs });
    let missing = mgr.assistant_call(chat.id, "workflow_run", &run(json!([]))).await.unwrap_err();
    assert!(missing.to_string().contains("alvo"), "a entrada que falta é dita antes de virar pedido: {missing}");
    assert!(mgr.assistant_actions(chat.id).unwrap().is_empty());
    let started = parsed(&mgr.assistant_call(chat.id, "workflow_run", &run(json!(["alvo=a branch x"]))).await.unwrap());
    let id: Uuid = started["run"].as_str().unwrap().parse().unwrap();
    // O fim volta sozinho para a conversa que pediu.
    assert!(started["next"].as_str().unwrap().contains("sozinho"), "{started}");
    assert_eq!(mgr.watches(chat.id).unwrap().iter().map(|w| (w.target, w.workflow)).collect::<Vec<_>>(), [(id, true)]);
    let made = mgr.workflow_run(id).unwrap().run;
    // Em nome da pessoa, como a versão anterior também entende; o id leva à conversa.
    assert_eq!((made.origin, made.origin_id, made.project), (Some(av_core::workflows::WorkflowRunOrigin::User), Some(chat.id), project.id));
    assert_eq!(mgr.assistant_actions(chat.id).unwrap()[0].summary, "Rodar o workflow Revisão em App (read_only, alvo: a branch x)");

    let list = parsed(&mgr.assistant_call(chat.id, "workflows", &json!({ "project": "App" })).await.unwrap());
    assert_eq!((&list["workflows"][0]["inputs"][0]["required"], &list["runs"][0]["status"]), (&json!(true), &json!("waiting_human")), "{list}");
    let report = parsed(&mgr.assistant_call(chat.id, "workflow_report", &json!({ "id": id })).await.unwrap());
    assert_eq!(report["steps"][0]["confirm"], "Reviso a branch x?");

    // A dela para na hora; retomar é outra execução, também dela. A que o usuário abriu pede o clique.
    let control = |id: Uuid, action: &str| json!({ "id": id, "action": action });
    let early = mgr.assistant_call(chat.id, "workflow_control", &control(id, "resume")).await.unwrap_err();
    assert!(early.to_string().contains("ainda não terminou"), "{early}");
    let stopped = parsed(&mgr.assistant_call(chat.id, "workflow_control", &control(id, "cancel")).await.unwrap());
    assert_eq!(stopped["status"], "cancelled");
    let again = parsed(&mgr.assistant_call(chat.id, "workflow_control", &control(id, "resume")).await.unwrap());
    assert_eq!(mgr.workflow_run(again["run"].as_str().unwrap().parse().unwrap()).unwrap().run.origin_id, Some(chat.id));
    let inputs = HashMap::from([("alvo".to_owned(), "main".to_owned())]);
    let theirs = mgr.run_workflow(WorkflowRequest::new(project.id, "revisar", inputs, WorkflowOrigin::User)).unwrap();
    let reply = mgr.assistant_call(chat.id, "workflow_control", &control(theirs.id, "cancel")).await.unwrap();
    assert!(reply.starts_with("pendente") && reply.contains("não foi pedida por esta conversa"), "{reply}");
    assert!(!mgr.workflow_run(theirs.id).unwrap().run.status.is_finished());
}

#[tokio::test]
async fn o_agendamento_sempre_pede_o_clique_e_mudar_guarda_o_que_nao_veio() {
    use av_core::schedules::{Recurrence, ScheduleTarget};
    let mgr = manager(Limits::default());
    let project = mgr.add_project(folder().to_str().unwrap(), Some("App".into())).unwrap();
    let chat = conversation(&mgr, None).await;
    let weekly = json!({ "name": "PRs da semana", "every": "daily", "time": "09:00", "weekdays": ["seg"], "project": "App", "prompt": "Revise os PRs abertos.\nListe os parados." });

    let reply = mgr.assistant_call(chat.id, "schedule_save", &weekly).await.unwrap();
    assert!(reply.starts_with("pendente") && mgr.schedules().unwrap().is_empty(), "nada é gravado antes do clique, nem no total: {reply}");
    let asked = pending(&mgr, chat.id);
    assert_eq!(asked.summary, "Criar o agendamento PRs da semana (seg às 09:00): tarefa em App: Revise os PRs abertos.");
    // O cartão mostra o pedido inteiro e a primeira data.
    assert!(asked.guarded && asked.arguments["prompt"].as_str().unwrap().contains("Liste os parados.") && asked.arguments["next_run"].is_string());
    assert_eq!(mgr.assistant_decide(chat.id, asked.id, true).await.unwrap().state, ActionState::Done);
    let made = mgr.schedules().unwrap().remove(0);
    assert!(made.enabled && made.next_run.is_some());

    // Só a hora muda: o alvo e os dias saem do que já existe.
    let later = json!({ "schedule": "prs da semana", "every": "daily", "time": "14:00", "weekdays": ["seg", "qui"] });
    mgr.assistant_call(chat.id, "schedule_save", &later).await.unwrap();
    let asked = pending(&mgr, chat.id);
    assert!(asked.summary.starts_with("Mudar o agendamento PRs da semana (seg, qui às 14:00)"), "{}", asked.summary);
    mgr.assistant_decide(chat.id, asked.id, true).await.unwrap();
    let changed = mgr.schedule(made.id).unwrap();
    assert_eq!(changed.recurrence, Recurrence::Daily { time: "14:00".into(), weekdays: vec![1, 4] });
    assert!(matches!(&changed.target, ScheduleTarget::Task { project_id, prompt, .. } if *project_id == project.id && prompt.contains("Liste os parados.")));
    let listed = parsed(&mgr.assistant_call(chat.id, "schedules", &json!({})).await.unwrap());
    assert_eq!((&listed[0]["when"], &listed[0]["what"]), (&json!("seg, qui às 14:00"), &json!("tarefa em App: Revise os PRs abertos.")));

    for (action, summary) in [("off", "Desligar o agendamento PRs da semana"), ("delete", "Apagar o agendamento PRs da semana")] {
        mgr.assistant_call(chat.id, "schedule_control", &json!({ "schedule": made.id, "action": action })).await.unwrap();
        let asked = pending(&mgr, chat.id);
        assert_eq!((asked.summary.as_str(), asked.guarded), (summary, true));
        assert_eq!(mgr.schedules().unwrap()[0].enabled, action == "off");
        assert_eq!(mgr.assistant_decide(chat.id, asked.id, true).await.unwrap().state, ActionState::Done);
    }
    assert!(mgr.schedules().unwrap().is_empty());

    // O que falta ou não existe é dito na hora.
    for (args, says) in [
        (json!({ "name": "x", "project": "App", "prompt": "y" }), "every"),
        (json!({ "name": "x", "every": "daily", "time": "09:00" }), "prompt"),
        (json!({ "name": "x", "every": "daily", "time": "09:00", "prompt": "y" }), "project"),
        (json!({ "name": "x", "every": "once", "at": "2020-01-01T09:00", "project": "App", "prompt": "y" }), "já passou"),
        (json!({ "schedule": "outro", "time": "09:00" }), "não existe"),
    ] {
        let error = mgr.assistant_call(chat.id, "schedule_save", &args).await.unwrap_err().to_string();
        assert!(error.contains(says), "{args}: {error}");
    }
}

/// O `@assistente` de uma conversa só leitura não sobe o acesso dela: o serviço e o workflow que escreve pedem o clique, e o bot só lê.
#[tokio::test]
async fn a_mencao_numa_conversa_so_leitura_nao_sobe_o_acesso_dela() {
    let mgr = manager(Limits::default());
    mgr.set_workflows_dir(folder());
    let runner = std::sync::Arc::new(Runner::default());
    mgr.set_service_runner(runner.clone());
    let app = mgr.add_project(folder().to_str().unwrap(), Some("App".into())).unwrap();
    mgr.create_service(app.id, serde_json::from_value(json!({ "name": "API", "command": "x" })).unwrap()).unwrap();
    mgr.save_bot(None, serde_json::from_value(json!({ "name": "Revisor", "instructions": "Revise.", "home_project": app.id })).unwrap()).unwrap();
    let source = |permission: &str| format!("version: 3\nname: x\nsteps:\n  - {{id: a, agent: claude, prompt: oi, permission: {permission}}}\n");
    mgr.create_workflow("ler", &source("read-only")).unwrap();
    // A confirmação segura a execução: ela ainda não acabou quando é cancelada.
    mgr.create_workflow("mexer", "version: 3\nname: mexer\nsteps:\n  - {id: ok, type: confirm, message: \"Mexo?\"}\n  - {id: a, agent: claude, prompt: oi, permission: edit}\n").unwrap();
    let mother = settled(&mgr, mgr.submit(TaskSpec { cwd: app.path.clone(), ..spec(&folder(), "oi") }).unwrap().id).await;
    let helper = settled(&mgr, mgr.assistant_ask(mother.id, "suba a API", Vec::new()).unwrap().id).await;
    assert_eq!(helper.spec.autonomy, Autonomy::ReadOnly);
    const ABOVE: &str = "mais acesso do que esta conversa tem";

    for action in ["start", "stop", "restart"] {
        let reply = mgr.assistant_call(helper.id, "service_control", &json!({ "name": "API", "action": action })).await.unwrap();
        assert!(reply.starts_with("pendente") && reply.contains(ABOVE), "{action}: {reply}");
    }
    assert!(runner.0.lock().unwrap().is_empty(), "nada roda antes do clique");
    let asked = pending(&mgr, helper.id);
    assert_eq!(mgr.assistant_decide(helper.id, asked.id, true).await.unwrap().state, ActionState::Done);
    assert_eq!(*runner.0.lock().unwrap(), ["service_restart API"]);

    let run = |workflow: &str| json!({ "workflow": workflow, "project": "App" });
    let reply = mgr.assistant_call(helper.id, "workflow_run", &run("mexer")).await.unwrap();
    assert!(reply.starts_with("pendente") && reply.contains(ABOVE), "{reply}");
    let asked = pending(&mgr, helper.id);
    assert_eq!(asked.summary, "Rodar o workflow mexer em App (full)", "o cartão diz o acesso");
    let done = mgr.assistant_decide(helper.id, asked.id, true).await.unwrap();
    let id: Uuid = parsed(done.result.as_deref().unwrap())["run"].as_str().unwrap().parse().unwrap();
    // Cancelar a dela não sobe nada. Retomar roda de novo o que escreve: outro clique. O que só lê segue o nível.
    let control = |action: &str| json!({ "id": id, "action": action });
    assert_eq!(parsed(&mgr.assistant_call(helper.id, "workflow_control", &control("cancel")).await.unwrap())["status"], "cancelled");
    let reply = mgr.assistant_call(helper.id, "workflow_control", &control("resume")).await.unwrap();
    assert!(reply.starts_with("pendente") && reply.contains(ABOVE), "{reply}");
    assert!(parsed(&mgr.assistant_call(helper.id, "workflow_run", &run("ler")).await.unwrap())["run"].is_string());

    // O bot atende sem clique porque não passa do acesso da conversa, e o registro diz com qual ele roda.
    let ask = json!({ "project": "App", "prompt": "Confira o README", "bot": "revisor" });
    let id: Uuid = parsed(&mgr.assistant_call(helper.id, "task_delegate", &ask).await.unwrap())["id"].as_str().unwrap().parse().unwrap();
    assert_eq!(settled(&mgr, id).await.spec.autonomy, Autonomy::ReadOnly);
    assert_eq!(mgr.assistant_actions(helper.id).unwrap().last().unwrap().summary, "Delegar em App (bot Revisor, read_only): Confira o README");
}

/// O clique vale para o que o cartão mostrou: o que mudou depois do pedido o recusa, em vez de ser desfeito.
#[tokio::test]
async fn aprovar_nao_desfaz_o_que_o_usuario_mudou_depois_do_pedido() {
    use av_core::preferences::PreferenceSource;
    use av_core::schedules::{ScheduleInput, ScheduleTarget};
    let mgr = manager(Limits::default());
    mgr.set_workflows_dir(folder());
    let app = mgr.add_project(folder().to_str().unwrap(), Some("App".into())).unwrap();
    let chat = conversation(&mgr, Some("ask")).await;
    let ask = async |tool: &str, args: Value| {
        assert!(mgr.assistant_call(chat.id, tool, &args).await.unwrap().starts_with("pendente"));
        pending(&mgr, chat.id).id
    };
    let refused = async |action: Uuid| {
        let done = mgr.assistant_decide(chat.id, action, true).await.unwrap();
        assert_eq!(done.state, ActionState::Failed, "{done:?}");
        assert!(done.result.as_deref().unwrap().contains("desde o pedido: peça de novo"), "{done:?}");
    };

    // O usuário desliga o agendamento e corrige o texto enquanto o pedido de mudar a hora espera.
    let target = |prompt: &str| ScheduleTarget::Task { project_id: app.id, preset_id: None, prompt: prompt.into() };
    let daily = json!({ "name": "PRs", "recurrence": { "every": "daily", "time": "09:00", "weekdays": [] }, "target": target("Revise os PRs") });
    let made = mgr.save_schedule(None, serde_json::from_value(daily).unwrap()).unwrap();
    let later = json!({ "schedule": "PRs", "every": "daily", "time": "14:00" });
    let asked = ask("schedule_save", later.clone()).await;
    let edited = mgr.save_schedule(Some(made.id), ScheduleInput { enabled: Some(false), target: target("Revise só os parados"), ..made.input() }).unwrap();
    refused(asked).await;
    assert_eq!(mgr.schedule(made.id).unwrap().input(), edited.input());
    // O que o relógio anota não conta como mudança.
    mgr.save_schedule(Some(made.id), made.input()).unwrap();
    let asked = ask("schedule_save", later).await;
    mgr.run_schedule_now(made.id).unwrap();
    assert_eq!(mgr.assistant_decide(chat.id, asked, true).await.unwrap().state, ActionState::Done);
    assert_eq!(mgr.schedule(made.id).unwrap().recurrence.text(), "todo dia às 14:00");

    let kept = mgr.add_preference("PR com imagens", PreferenceSource::User).unwrap();
    for (tool, args) in [("preference_save", json!({ "preference": kept.id, "text": "PR sem imagens" })), ("preference_remove", json!({ "preference": kept.id }))] {
        let before = mgr.preferences().unwrap()[0].text.clone();
        let asked = ask(tool, args).await;
        mgr.edit_preference(kept.id, &format!("{before}, de antes e depois"), None).unwrap();
        refused(asked).await;
        assert_eq!(mgr.preferences().unwrap()[0].text, format!("{before}, de antes e depois"), "{tool}");
    }

    // O workflow e o bot que ganharam acesso não rodam com mais do que o cartão disse.
    let source = |permission: &str| format!("version: 3\nname: ler\nsteps:\n  - {{id: a, agent: claude, prompt: oi, permission: {permission}}}\n");
    mgr.create_workflow("ler", &source("read-only")).unwrap();
    let asked = ask("workflow_run", json!({ "workflow": "ler", "project": "App" })).await;
    mgr.save_workflow("ler", &source("edit"), None).unwrap();
    refused(asked).await;
    assert!(mgr.workflow_runs(&Default::default()).unwrap().is_empty());
    let preset = |autonomy: &str| serde_json::from_value::<av_core::PresetInput>(json!({ "name": "Leitor", "agent": "claude_code", "autonomy": autonomy })).unwrap();
    let reader = mgr.create_preset(preset("read_only")).unwrap();
    let bot = json!({ "name": "Revisor", "instructions": "Revise.", "home_project": app.id, "preset_id": reader.id });
    mgr.save_bot(None, serde_json::from_value(bot).unwrap()).unwrap();
    let asked = ask("task_delegate", json!({ "project": "App", "prompt": "Confira", "bot": "Revisor" })).await;
    mgr.update_preset(reader.id, preset("full")).unwrap();
    refused(asked).await;
    assert!(mgr.bot_runs(mgr.bots().unwrap()[0].id, 10).unwrap().is_empty());
}

/// Quem agenda um workflow vê o acesso e as entradas com que ele vai rodar sozinho.
#[tokio::test]
async fn agendar_um_workflow_diz_o_acesso_e_leva_as_entradas_ao_cartao() {
    let mgr = manager(Limits::default());
    mgr.set_workflows_dir(folder());
    mgr.add_project(folder().to_str().unwrap(), Some("App".into())).unwrap();
    let source = "version: 3\nname: limpar\ninputs: [{id: alvo, required: true}]\nsteps:\n  - {id: a, agent: claude, prompt: \"{{ inputs.alvo }}\", permission: edit}\n";
    mgr.create_workflow("limpar", source).unwrap();
    let chat = conversation(&mgr, None).await;
    let args = json!({ "name": "Faxina", "every": "daily", "time": "03:00", "workflow": "limpar", "project": "App", "inputs": ["alvo=main"] });
    assert!(mgr.assistant_call(chat.id, "schedule_save", &args).await.unwrap().starts_with("pendente"));
    let asked = pending(&mgr, chat.id);
    assert_eq!(asked.summary, "Criar o agendamento Faxina (todo dia às 03:00): workflow limpar em App (full)");
    assert_eq!(asked.arguments["input"]["target"]["inputs"], json!({ "alvo": "main" }));
}

#[tokio::test]
async fn a_pergunta_de_um_agent_aparece_e_a_resposta_so_vai_com_o_clique() {
    use av_core::questions::{QuestionInput, QuestionState};
    let mgr = manager(Limits::default());
    let chat = conversation(&mgr, None).await;
    let asker = settled(&mgr, mgr.submit(spec(&folder(), "migre o banco")).unwrap().id).await;
    settled(&mgr, mgr.submit(spec(&folder(), "só terminou")).unwrap().id).await;
    let question = |text: &str| QuestionInput { text: text.into(), options: vec!["Manter".into(), "Remover".into()], ..Default::default() };
    mgr.create_question(asker.id, question("Manter a coluna antiga?")).unwrap();

    let waiting = parsed(&mgr.assistant_call(chat.id, "conversations", &json!({ "waiting": true })).await.unwrap());
    assert_eq!(waiting.as_array().unwrap().len(), 1, "{waiting}");
    assert_eq!((&waiting[0]["id"], &waiting[0]["questions"][0]["options"][1]), (&json!(asker.id), &json!("Remover")));

    let reply = mgr.assistant_call(chat.id, "question_answer", &json!({ "id": asker.id, "answer": "remover" })).await.unwrap();
    assert!(reply.starts_with("pendente"), "nem no total o assistente responde sozinho: {reply}");
    assert_eq!(mgr.get_task(asker.id).unwrap().questions[0].state, QuestionState::Open);
    let asked = pending(&mgr, chat.id);
    assert!(asked.guarded && asked.summary.ends_with("(“Manter a coluna antiga?”): B) Remover"), "{}", asked.summary);
    assert_eq!(mgr.assistant_decide(chat.id, asked.id, true).await.unwrap().state, ActionState::Done);
    let answered = settled(&mgr, asker.id).await;
    assert_eq!((answered.questions[0].answer.as_deref(), answered.turns), (Some("B) Remover"), 2));

    // Sem pergunta, ou com duas abertas, ele precisa dizer qual.
    let none = mgr.assistant_call(chat.id, "question_answer", &json!({ "id": asker.id, "answer": "a" })).await.unwrap_err();
    assert!(none.to_string().contains("task_message"), "{none}");
    for text in ["Qual porta?", "Qual banco?"] {
        mgr.create_question(asker.id, question(text)).unwrap();
    }
    let which = mgr.assistant_call(chat.id, "question_answer", &json!({ "id": asker.id, "answer": "a" })).await.unwrap_err();
    assert!(which.to_string().contains("#2 Qual porta?"), "{which}");
    assert!(mgr.assistant_call(chat.id, "question_answer", &json!({ "id": asker.id, "answer": "a", "question": 3 })).await.is_ok());
}

#[tokio::test]
async fn o_bot_recebe_o_pedido_como_subtarefa_e_com_o_acesso_dele() {
    let mgr = manager(Limits::default());
    let [app, site] = ["App", "Site"].map(|name| mgr.add_project(folder().to_str().unwrap(), Some(name.into())).unwrap());
    let bot = mgr.save_bot(None, serde_json::from_value(json!({ "name": "Revisor", "instructions": "Revise.", "home_project": app.id })).unwrap()).unwrap();
    // Em perguntar a conversa só lê; o bot aprovado nela roda com o acesso dele.
    let chat = conversation(&mgr, Some("ask")).await;
    let ask = |more: Value| {
        let mut args = json!({ "project": "App", "prompt": "Confira o README", "bot": "revisor" });
        args.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        args
    };
    assert!(mgr.assistant_call(chat.id, "task_delegate", &ask(json!({}))).await.unwrap().starts_with("pendente"));
    let asked = pending(&mgr, chat.id);
    assert_eq!(asked.summary, "Delegar em App (bot Revisor, full): Confira o README");
    let done = mgr.assistant_decide(chat.id, asked.id, true).await.unwrap();
    assert_eq!(done.state, ActionState::Done, "{done:?}");
    let id: Uuid = parsed(done.result.as_deref().unwrap())["id"].as_str().unwrap().parse().unwrap();
    let run = settled(&mgr, id).await;
    assert_eq!((run.parent_id, run.spec.autonomy, run.meta.get("bot.id")), (Some(chat.id), Autonomy::Full, Some(&bot.id.to_string())));
    assert_eq!(run.meta.get(META_FROM), Some(&chat.id.to_string()), "a execução é desta conversa");

    for (more, says) in [(json!({ "preset": "x" }), "não combina com `bot`"), (json!({ "project": site.name }), "não alcança"), (json!({ "bot": "Outro" }), "não existe")] {
        let error = mgr.assistant_call(chat.id, "task_delegate", &ask(more)).await.unwrap_err().to_string();
        assert!(error.contains(says), "{error}");
    }
    // O teto do projeto vale também para o bot: acima dele, só com o clique, também no total.
    mgr.set_terminal_delegation(app.id, Some(Autonomy::ReadOnly)).unwrap();
    let total = conversation(&mgr, None).await;
    let reply = mgr.assistant_call(total.id, "task_delegate", &ask(json!({}))).await.unwrap();
    assert!(reply.contains("mais acesso que o teto do projeto"), "{reply}");
}

/// A tarefa que roda na worktree de outra (a subtarefa de uma isolada) continua sendo do projeto para o assistente.
#[tokio::test]
async fn tarefa_na_worktree_de_outra_continua_do_projeto_para_o_assistente() {
    let mgr = manager(Limits::default());
    let dir = repo();
    let app = mgr.add_project(dir.to_str().unwrap(), Some("App".into())).unwrap();
    let chat_in = |cwd: &std::path::Path, isolated: bool| {
        let spec: TaskSpec =
            serde_json::from_value(json!({ "agent": "claude_code", "prompt": "oi", "cwd": cwd, "autonomy": "full", "chat": true, "isolated": isolated })).unwrap();
        mgr.submit(spec).unwrap().id
    };
    let owner = settled(&mgr, chat_in(&dir, true)).await;
    let worktree = PathBuf::from(&owner.worktree.expect("a isolada tem worktree").path);
    let inside = settled(&mgr, chat_in(&worktree, false)).await;

    // Chamado de dentro dela, o assistente sabe de que projeto é e acha a própria conversa que o chamou.
    let helper = settled(&mgr, mgr.assistant_ask(inside.id, "veja esta conversa", Vec::new()).unwrap().id).await;
    let detail = parsed(&mgr.assistant_call(helper.id, "conversation", &json!({ "id": inside.id })).await.unwrap());
    assert_eq!(detail["project"], json!(app.name), "{detail}");
    let listed = parsed(&mgr.assistant_call(helper.id, "conversations", &json!({ "type": "chat" })).await.unwrap());
    assert!(listed.as_array().unwrap().iter().any(|row| row["id"] == json!(inside.id)), "{listed}");
}

/// Sem a sessão viva não há como entrar no turno: a mensagem espera na fila e abre o seguinte.
#[tokio::test]
async fn a_mensagem_a_uma_tarefa_rodando_sem_a_sessao_viva_espera_na_fila() {
    let dir = folder();
    let slow = dir.join("lento");
    let claude = av_fake_cli::sh(
        &dir.join("claude"),
        &format!(
            r#"echo '{{"type":"system","subtype":"init","session_id":"sessao","model":"fake"}}'
while [ -f '{}' ]; do sleep 0.1; done
echo '{{"type":"result","subtype":"success","result":"Certo."}}'"#,
            av_fake_cli::sh_path(&slow)
        ),
    );
    let limits = Limits { live_sessions: 0, ..Limits::default() };
    let mgr = Manager::with_limits(Store::in_memory().unwrap(), HashMap::from([(AgentKind::ClaudeCode, claude)]), limits).unwrap();
    let project = mgr.add_project(folder().to_str().unwrap(), Some("App".into())).unwrap();
    for own in [false, true] {
        let chat = conversation(&mgr, None).await;
        std::fs::write(&slow, "").unwrap();
        let id: Uuid = if own {
            let reply = mgr.assistant_call(chat.id, "task_delegate", &json!({ "project": "App", "prompt": "Corrija o login" })).await.unwrap();
            parsed(&reply)["id"].as_str().unwrap().parse().unwrap()
        } else {
            mgr.submit(spec(std::path::Path::new(&project.path), "Do usuário")).unwrap().id
        };
        while mgr.get_task(id).unwrap().session_id.is_none() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        let args = json!({ "id": id, "text": "Rode os testes também" });
        let mut sent = mgr.assistant_call(chat.id, "task_message", &args).await.unwrap();
        if !own {
            assert!(sent.starts_with("pendente"), "{sent}");
            let done = mgr.assistant_decide(chat.id, pending(&mgr, chat.id).id, true).await.unwrap();
            assert_eq!(done.state, ActionState::Done, "{done:?}");
            sent = done.result.unwrap();
        }
        let sent = parsed(&sent);
        assert_eq!((&sent["delivery"], &sent["queued"]), (&json!("queued"), &json!(1)), "{own}: {sent}");
        assert_eq!(mgr.get_task(id).unwrap().turns, 1, "{own}: nada abriu ainda");

        std::fs::remove_file(&slow).unwrap();
        for _ in 0..400 {
            let task = mgr.get_task(id).unwrap();
            if task.turns == 2 && task.status.is_settled() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        let task = mgr.get_task(id).unwrap();
        assert_eq!((task.turns, task.queue.len(), task.status.is_settled()), (2, 0, true), "{own}");

        // Parada, a mensagem abre o turno na hora, e a resposta diz isso.
        if own {
            let sent = parsed(&mgr.assistant_call(chat.id, "task_message", &args).await.unwrap());
            assert_eq!((&sent["delivery"], &sent["queued"]), (&json!("new_turn"), &json!(0)), "{sent}");
            settled(&mgr, id).await;
            settled(&mgr, chat.id).await;
            let results = mgr.deliveries(chat.id).unwrap();
            assert!(!results.is_empty() && results.iter().all(|d| d.child == id), "o resultado volta à conversa: {results:?}");
        }
    }
}

/// Quem escreveu cada mensagem da conversa, sem a primeira.
fn authors(mgr: &Manager, id: Uuid) -> Vec<Option<(String, bool)>> {
    let events = mgr.events(id, None).unwrap().into_iter();
    events.filter_map(|e| match e.kind { EventKind::UserMessage { author, .. } => Some(author.map(|a| (a.name, a.approved))), _ => None }).skip(1).collect()
}

#[tokio::test]
async fn a_mensagem_aprovada_a_tarefa_alheia_e_do_assistente_e_nao_do_usuario() {
    use av_core::comms::{MessageTag, NodeRef};
    let dir = folder();
    let read = dir.join("lido");
    let claude = av_fake_cli::sh(
        &dir.join("claude"),
        &format!(
            r#"cat >> '{}'
echo '{{"type":"system","subtype":"init","session_id":"sessao","model":"fake"}}'
echo '{{"type":"result","subtype":"success","result":"Certo."}}'"#,
            av_fake_cli::sh_path(&read)
        ),
    );
    let limits = Limits { live_sessions: 0, ..Limits::default() };
    let mgr = Manager::with_limits(Store::in_memory().unwrap(), HashMap::from([(AgentKind::ClaudeCode, claude)]), limits).unwrap();
    let chat = conversation(&mgr, None).await;
    let theirs = settled(&mgr, mgr.submit(spec(&folder(), "Do usuário")).unwrap().id).await;
    mgr.assistant_call(chat.id, "task_message", &json!({ "id": theirs.id, "text": "Mescle o site" })).await.unwrap();
    mgr.assistant_decide(chat.id, pending(&mgr, chat.id).id, true).await.unwrap();
    let after = settled(&mgr, theirs.id).await;
    assert!(!after.asked_by_user, "a autoria não muda de quem é o pedido");
    assert_eq!(authors(&mgr, theirs.id), [Some(("Assistente".into(), true))]);
    let read = std::fs::read_to_string(&read).unwrap();
    assert!(read.contains("[agent-vision] Mensagem de `Assistente`, o assistente do agent-vision. O usuário aprovou o envio") && read.contains("Mescle o site"), "{read}");

    // A mesma mensagem aparece nas duas árvores, da conversa para a tarefa, e o usuário só conta com o que escreveu.
    let sides = [chat.id, theirs.id].map(|id| mgr.comms_tree(&NodeRef::Task { id }).unwrap().messages);
    let sent = sides.each_ref().map(|messages| messages.iter().find(|m| m.author.is_some()).unwrap());
    assert_eq!(sent[0].id, sent[1].id);
    assert_eq!((&sent[1].from, &sent[1].to), (&Some(NodeRef::Task { id: chat.id }), &Some(NodeRef::Task { id: theirs.id })));
    assert_eq!((sent[0].to_name.as_deref(), sent[1].tag), (Some("Do usuário"), Some(MessageTag::Instruction)));
    assert_eq!(sides[1].iter().filter(|m| m.tag == Some(MessageTag::User)).count(), 1);

    // O log diz de quem ela é, para quem a repetir depois de uma falha.
    let seq = mgr.events(theirs.id, None).unwrap().into_iter().rev().find(|e| matches!(e.kind, EventKind::UserMessage { .. })).unwrap().seq;
    let said = mgr.sent_message(theirs.id, seq).unwrap().unwrap();
    assert!(said.text == "Mescle o site" && said.author.is_some() && said.origin == Some(av_core::MessageOrigin::Agent));
    let found = mgr.search("Mescle", 5, None).unwrap();
    assert!(found.iter().flat_map(|r| &r.hits).any(|h| h.kind == "user_message" && h.author.as_deref() == Some("Assistente")), "{found:?}");
    // O contexto que outro agent recebe também não a põe na boca do usuário.
    let context = av_core::bots::conversation_context(&mgr.events(theirs.id, None).unwrap()).unwrap();
    assert!(context.contains("**Assistente (aprovado pelo usuário):** Mescle o site") && context.contains("**Usuário:** Do usuário"), "{context}");
}

#[tokio::test]
async fn a_resposta_do_assistente_a_uma_pergunta_diz_quem_a_escreveu() {
    let mgr = manager(Limits::default());
    let chat = conversation(&mgr, None).await;
    let theirs = settled(&mgr, mgr.submit(spec(&folder(), "Do usuário")).unwrap().id).await;
    let question = av_core::questions::QuestionInput { text: "Qual porta?".into(), options: vec!["8080".into(), "9090".into()], ..Default::default() };
    mgr.create_question(theirs.id, question).unwrap();
    mgr.assistant_call(chat.id, "question_answer", &json!({ "id": theirs.id, "answer": "8080" })).await.unwrap();
    mgr.assistant_decide(chat.id, pending(&mgr, chat.id).id, true).await.unwrap();
    settled(&mgr, theirs.id).await;
    assert_eq!(authors(&mgr, theirs.id), [Some(("Assistente".into(), true))]);
}

/// A resposta lida por uma ferramenta não abre turno: o autor vai na própria ferramenta e na conversa, no meio do turno.
#[tokio::test(flavor = "multi_thread")]
async fn a_resposta_do_assistente_lida_no_meio_do_turno_mantem_o_autor() {
    use av_core::comms::NodeRef;
    let dir = folder();
    let (hold, step) = (dir.join("segura"), dir.join("passo"));
    let claude = av_fake_cli::sh(
        &dir.join("claude"),
        &format!(
            r#"echo '{{"type":"system","subtype":"init","session_id":"sessao","model":"fake"}}'
echo '{{"type":"assistant","message":{{"content":[{{"type":"tool_use","id":"t1","name":"mcp__agent_vision__question_wait","input":{{}}}}]}}}}'
while [ -f '{}' ]; do sleep 0.05; done
echo '{{"type":"user","message":{{"content":[{{"type":"tool_result","tool_use_id":"t1","content":"ok"}}]}}}}'
while [ -f '{}' ]; do sleep 0.05; done
echo '{{"type":"result","subtype":"success","result":"Certo."}}'"#,
            av_fake_cli::sh_path(&hold), av_fake_cli::sh_path(&step)
        ),
    );
    let limits = Limits { live_sessions: 0, ..Limits::default() };
    let mgr = Manager::with_limits(Store::in_memory().unwrap(), HashMap::from([(AgentKind::ClaudeCode, claude)]), limits).unwrap();
    let chat = conversation(&mgr, None).await;
    std::fs::write(&hold, "").unwrap();
    std::fs::write(&step, "").unwrap();
    let id = mgr.submit(spec(&folder(), "Do usuário")).unwrap().id;
    let until = async |done: &dyn Fn() -> bool| {
        for _ in 0..500 {
            if done() { return }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("não chegou");
    };
    until(&|| mgr.events(id, None).unwrap().iter().any(|e| matches!(e.kind, EventKind::ToolCall { .. }))).await;
    let ask = |text: &str| mgr.create_question(id, av_core::questions::QuestionInput { text: text.into(), ..Default::default() }).unwrap();
    ask("Qual porta?");
    ask("Qual banco?");
    mgr.assistant_call(chat.id, "question_answer", &json!({ "id": id, "question": 1, "answer": "8080" })).await.unwrap();
    mgr.assistant_decide(chat.id, pending(&mgr, chat.id).id, true).await.unwrap();
    // A do próprio usuário segue sem autor, e fora da conversa quando é lida assim.
    mgr.answer_question(id, 2, &av_core::questions::QuestionAnswer { option: None, text: Some("SQLite".into()) }).unwrap();

    let read: Value = serde_json::from_str(&av_core::orchestration::question(&mgr, id, "question_status", &json!({})).await.unwrap()).unwrap();
    assert_eq!((&read["questions"][0]["answer"], &read["questions"][0]["answered_by"]), (&json!("8080"), &json!("Assistente (aprovado pelo usuário)")));
    assert_eq!((&read["questions"][1]["answer"], &read["questions"][1]["answered_by"]), (&json!("SQLite"), &Value::Null));
    assert!(mgr.get_task(id).unwrap().queue.is_empty());
    std::fs::remove_file(&hold).unwrap();
    until(&|| !authors(&mgr, id).is_empty()).await;
    // Ainda rodando: a conversa e a comunicação já dizem quem respondeu.
    assert!(!mgr.get_task(id).unwrap().status.is_idle());
    assert_eq!(authors(&mgr, id), [Some(("Assistente".into(), true))]);
    for side in [chat.id, id] {
        let messages = mgr.comms_tree(&NodeRef::Task { id: side }).unwrap().messages;
        assert_eq!(messages.iter().filter(|m| m.author.is_some() && m.from == Some(NodeRef::Task { id: chat.id })).count(), 1);
    }
    let kinds: Vec<_> = mgr.events(id, None).unwrap().into_iter().filter(|e| matches!(e.kind, EventKind::ToolResult { .. } | EventKind::UserMessage { .. })).skip(1).collect();
    assert!(matches!(kinds[0].kind, EventKind::ToolResult { .. }) && matches!(kinds[1].kind, EventKind::UserMessage { .. }), "{kinds:?}");
    std::fs::remove_file(&step).unwrap();
    settled(&mgr, id).await;
    // Lida de novo, não se repete na conversa.
    let again: Value = serde_json::from_str(&av_core::orchestration::question(&mgr, id, "question_status", &json!({ "id": 1 })).await.unwrap()).unwrap();
    assert_eq!(again["questions"][0]["answered_by"], "Assistente (aprovado pelo usuário)");
    assert_eq!(authors(&mgr, id).len(), 1);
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

#[tokio::test(flavor = "multi_thread")]
async fn o_autor_sobrevive_a_fila_e_ao_reinicio_do_daemon() {
    let dir = folder();
    let slow = dir.join("lento");
    std::fs::write(&slow, "").unwrap();
    let claude = av_fake_cli::sh(
        &dir.join("claude"),
        &format!(
            r#"echo '{{"type":"system","subtype":"init","session_id":"sessao","model":"fake"}}'
case "$*" in *resume*) ;; *) while [ -f '{}' ]; do sleep 0.1; done ;; esac
echo '{{"type":"result","subtype":"success","result":"Certo."}}'"#,
            av_fake_cli::sh_path(&slow)
        ),
    );
    let db = dir.join("av.db");
    let open = |store: Store| {
        let limits = Limits { live_sessions: 0, ..Limits::default() };
        Manager::with_limits(store, HashMap::from([(AgentKind::ClaudeCode, claude.clone())]), limits).unwrap()
    };
    let (chat, id) = {
        let mgr = open(Store::open(&db).unwrap());
        std::fs::remove_file(&slow).unwrap();
        let chat = conversation(&mgr, None).await.id;
        std::fs::write(&slow, "").unwrap();
        let id = mgr.submit(spec(&folder(), "Do usuário")).unwrap().id;
        while mgr.get_task(id).unwrap().session_id.is_none() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        mgr.assistant_call(chat, "task_message", &json!({ "id": id, "text": "Mescle o site" })).await.unwrap();
        mgr.assistant_decide(chat, pending(&mgr, chat).id, true).await.unwrap();
        mgr.shutdown().await;
        (chat, id)
    };
    let mgr = open(reopen(&db).await);
    let queued = mgr.get_task(id).unwrap().queue.remove(0);
    assert_eq!(queued.author.as_ref().map(|a| (a.task, a.approved)), Some((chat, true)));
    mgr.send_queued_now(id, queued.id).unwrap();
    settled(&mgr, id).await;
    assert_eq!(authors(&mgr, id), [Some(("Assistente".into(), true))]);
}
