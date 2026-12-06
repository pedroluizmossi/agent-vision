//! O pedido a um bot com tarefa mãe (ADR 0034, issue #57): o `@bot` da conversa (`BotRunInput::parent_id`) e o
//! `ask_bot` de uma tarefa. A execução nasce como subtarefa, com a autonomia limitada pela da mãe, conta nos limites
//! da árvore e o resultado é entregue à mãe (ADR 0022).

mod scene;

use av_core::docbot::{BotInput, BotRunInput};
use av_core::manager::Limits;
use av_core::orchestration::{TOOLS, call};
use av_core::{AgentKind, Autonomy, DeliveryState, PresetInput, TaskStatus};
use scene::Scene;
use serde_json::json;
use uuid::Uuid;

/// O bot `name` com a casa na pasta da cena e, se houver, um preset com `autonomy`.
fn bot(s: &Scene, name: &str, autonomy: Option<Autonomy>) -> Uuid {
    let cwd = s.dir.path().join("cwd");
    let project = match s.mgr.projects().unwrap().into_iter().next() {
        Some(project) => project,
        None => s.mgr.add_project(cwd.to_str().unwrap(), Some("casa".into())).unwrap(),
    };
    let preset_id = autonomy.map(|autonomy| {
        s.mgr
            .create_preset(PresetInput {
                name: format!("preset de {name}"),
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
                connections: Vec::new(),
                skills: Vec::new(),
                commands: Vec::new(),
                avatar: None,
            })
            .unwrap()
            .id
    });
    let input = BotInput { name: name.into(), instructions: "Revise.".into(), preset_id, home_project: Some(project.id), ..BotInput::default() };
    s.mgr.save_bot(None, input).unwrap().id
}

fn ask(prompt: &str, parent: Uuid) -> BotRunInput {
    BotRunInput { prompt: prompt.into(), parent_id: Some(parent), ..BotRunInput::default() }
}

#[tokio::test]
async fn pedido_da_conversa_parada_vira_subtarefa_e_o_resultado_volta_para_ela() {
    let s = Scene::new();
    let revisor = bot(&s, "Revisor", None);
    let parent = s.submit("conversa").await;
    s.go("conversa");
    s.at(parent.id, 1, TaskStatus::Completed).await;

    let run = s.mgr.bot_run(revisor, ask("revise o diff", parent.id)).unwrap();
    assert_eq!((run.parent_id, run.root_id), (Some(parent.id), Some(parent.id)));
    assert_eq!(run.meta.get("bot.id").map(String::as_str), Some(revisor.to_string().as_str()));
    assert_eq!(run.title.as_deref(), Some("Revisor: revise o diff"));
    // A conversa parada passa a esperar a entrega.
    s.until(parent.id, |t| t.status == TaskStatus::Waiting).await;
    assert_eq!(s.states(parent.id), [(run.id, DeliveryState::Pending)]);

    s.go("revise");
    let done = s.at(parent.id, 2, TaskStatus::Completed).await;
    assert_eq!(s.delivered(done.id), [vec![run.id]]);
    assert!(s.prompts().contains("feito: revise"), "{}", s.prompts());
}

#[tokio::test]
async fn autonomia_da_execucao_nunca_passa_da_mae() {
    let s = Scene::new();
    let livre = bot(&s, "Livre", Some(Autonomy::Full));
    let leitor = bot(&s, "Leitor", Some(Autonomy::ReadOnly));
    let parent = s.submit("pai").await;
    // A mãe edita: o preset `full` cai para `edit`; o que já só lê continua só lendo.
    let run = s.mgr.bot_run(livre, ask("um", parent.id)).unwrap();
    assert_eq!(run.spec.autonomy, Autonomy::Edit);
    let run = s.mgr.bot_run(leitor, ask("dois", parent.id)).unwrap();
    assert_eq!(run.spec.autonomy, Autonomy::ReadOnly);

    // A mãe só lê: a execução também.
    let mut spec = s.spec("leitora");
    spec.autonomy = Autonomy::ReadOnly;
    let reader = s.submit_spec(spec).await;
    let run = s.mgr.bot_run(livre, ask("tres", reader.id)).unwrap();
    assert_eq!((run.spec.autonomy, run.spec.isolated), (Autonomy::ReadOnly, false));

    // Sem mãe, o pedido direto continua com a do preset.
    let alone = s.mgr.bot_run(livre, BotRunInput { prompt: "quatro".into(), ..BotRunInput::default() }).unwrap();
    assert_eq!((alone.spec.autonomy, alone.parent_id), (Autonomy::Full, None));
}

#[tokio::test]
async fn conta_nos_limites_da_arvore() {
    let s = Scene::with(Limits { max_tree_tasks: 1, ..Limits::default() });
    let revisor = bot(&s, "Revisor", None);
    let parent = s.submit("pai").await;
    s.mgr.bot_run(revisor, ask("um", parent.id)).unwrap();
    let err = s.mgr.bot_run(revisor, ask("dois", parent.id)).unwrap_err().to_string();
    assert!(err.contains("limite 1"), "{err}");
    // E o `delegate` vê a execução do bot na conta.
    assert!(s.mgr.delegate(parent.id, scene::delegation("tres")).is_err());
}

#[tokio::test]
async fn mae_cancelada_nao_pede() {
    let s = Scene::new();
    let revisor = bot(&s, "Revisor", None);
    let parent = s.submit("pai").await;
    s.mgr.cancel(parent.id).unwrap();
    s.until(parent.id, |t| t.status == TaskStatus::Cancelled).await;
    let err = s.mgr.bot_run(revisor, ask("um", parent.id)).unwrap_err().to_string();
    assert!(err.contains("cancelada"), "{err}");
}

#[tokio::test]
async fn tarefa_pede_ao_bot_pelo_mcp_e_acompanha_a_execucao() {
    let s = Scene::new();
    bot(&s, "Revisor", Some(Autonomy::Full));
    assert!(!TOOLS.iter().any(|t| t.name == "ask_bot"), "a extensão do Oh My Pi não as registra");
    let parent = s.submit("pai").await;

    let list: serde_json::Value = serde_json::from_str(&call(&s.mgr, parent.id, "list_bots", &json!({})).await.unwrap()).unwrap();
    assert_eq!(list["bots"][0]["bot"], "Revisor");
    let out: serde_json::Value =
        serde_json::from_str(&call(&s.mgr, parent.id, "ask_bot", &json!({ "bot": "revisor", "prompt": "olhe isto" })).await.unwrap())
            .unwrap();
    let id: Uuid = out["id"].as_str().unwrap().parse().unwrap();
    assert_eq!((out["bot"].as_str(), out["title"].as_str()), (Some("Revisor"), Some("Revisor: olhe isto")));
    assert!(out["note"].as_str().unwrap().contains("chega a você"), "{out}");
    let run = s.mgr.get_task(id).unwrap();
    assert_eq!((run.parent_id, run.spec.autonomy), (Some(parent.id), Autonomy::Edit));

    // `wait` e `result` alcançam a execução, como uma subtarefa.
    s.go("olhe");
    let waited = call(&s.mgr, parent.id, "wait", &json!({ "ids": [id.to_string()], "timeout_seconds": 10 })).await.unwrap();
    assert!(waited.contains(&id.to_string()), "{waited}");
    let result = call(&s.mgr, parent.id, "result", &json!({ "id": id.to_string() })).await.unwrap();
    assert!(result.contains("feito: olhe"), "{result}");

    // Projeto que o bot não alcança, bot que não existe e tarefa parada recusam.
    let fora = tempfile::tempdir().unwrap();
    s.mgr.add_project(fora.path().to_str().unwrap(), Some("fora".into())).unwrap();
    let err = call(&s.mgr, parent.id, "ask_bot", &json!({ "bot": "Revisor", "project": "fora" })).await.unwrap_err();
    assert!(err.contains("não alcança o projeto fora"), "{err}");
    let err = call(&s.mgr, parent.id, "ask_bot", &json!({ "bot": "Ninguém" })).await.unwrap_err();
    assert!(err.contains("list_bots"), "{err}");
    s.go("pai");
    s.until(parent.id, |t| t.status.is_settled()).await;
    let err = call(&s.mgr, parent.id, "ask_bot", &json!({ "bot": "Revisor" })).await.unwrap_err();
    assert!(err.contains("em execução"), "{err}");
}

#[tokio::test]
async fn roda_no_projeto_da_conversa_quando_o_bot_o_alcanca() {
    use av_core::docbot::{BotLinkInput, LinkEdit, PublishWhen};
    let s = Scene::new();
    let conversa = s.mgr.add_project(s.dir.path().join("cwd").to_str().unwrap(), Some("conversa".into())).unwrap();
    let casa_dir = tempfile::tempdir().unwrap();
    let casa = s.mgr.add_project(casa_dir.path().to_str().unwrap(), Some("casa".into())).unwrap();
    let input = BotInput { name: "Revisor".into(), instructions: "Revise.".into(), home_project: Some(casa.id), ..BotInput::default() };
    let revisor = s.mgr.save_bot(None, input.clone()).unwrap();
    let parent = s.submit("pai").await;

    // Sem alcançar o projeto da conversa: a casa do bot.
    let run = s.mgr.bot_run(revisor.id, ask("um", parent.id)).unwrap();
    assert_eq!(run.spec.cwd, casa.path);

    // Com um vínculo que chega nele: o projeto da conversa. `project_id` explícito ainda manda.
    let link = s
        .mgr
        .save_link(
            None,
            BotLinkInput {
                id: None,
                name: String::new(),
                from_project: conversa.id,
                to_project: casa.id,
                role: String::new(),
                read: Vec::new(),
                surface: Vec::new(),
                edit: LinkEdit::Off,
                ceiling: Autonomy::Edit,
                publish: PublishWhen::OnSourceRelease,
                instructions: String::new(),
            },
        )
        .unwrap();
    s.mgr.save_bot(Some(revisor.id), BotInput { link_ids: vec![link.id], ..input }).unwrap();
    let run = s.mgr.bot_run(revisor.id, ask("dois", parent.id)).unwrap();
    assert_eq!(run.spec.cwd, conversa.path);
    let run = s.mgr.bot_run(revisor.id, BotRunInput { project_id: Some(casa.id), ..ask("tres", parent.id) }).unwrap();
    assert_eq!(run.spec.cwd, casa.path);
}

#[tokio::test]
async fn contexto_da_conversa_vai_no_pedido() {
    let s = Scene::new();
    let revisor = bot(&s, "Revisor", None);
    let parent = s.submit("conversa sobre a porta 8080").await;
    s.go("conversa");
    s.at(parent.id, 1, TaskStatus::Completed).await;

    let run = s.mgr.bot_run(revisor, BotRunInput { context: true, ..ask("revise", parent.id) }).unwrap();
    assert!(run.spec.prompt.starts_with("revise\n\n---\n\nContexto da conversa"), "{}", run.spec.prompt);
    assert!(run.spec.prompt.contains("**Usuário:** conversa sobre a porta 8080"), "{}", run.spec.prompt);
    let plain = s.mgr.bot_run(revisor, ask("olhe", parent.id)).unwrap();
    assert_eq!(plain.spec.prompt, "olhe");
    // Sem tarefa que pede, não há conversa.
    assert!(s.mgr.bot_run(revisor, BotRunInput { prompt: "x".into(), context: true, ..BotRunInput::default() }).is_err());
}

#[tokio::test]
async fn continuar_manda_ao_mesmo_bot_e_o_resultado_volta() {
    let s = Scene::new();
    let revisor = bot(&s, "Revisor", None);
    let outro = bot(&s, "Outro", None);
    let parent = s.submit("conversa").await;
    s.go("conversa");
    s.at(parent.id, 1, TaskStatus::Completed).await;
    let run = s.mgr.bot_run(revisor, ask("revise", parent.id)).unwrap();

    // Rodando: ainda não dá para continuar.
    s.until(run.id, |t| t.status == TaskStatus::Running).await;
    let again = |prompt: &str| BotRunInput { continue_id: Some(run.id), ..ask(prompt, parent.id) };
    assert!(s.mgr.bot_run(revisor, again("ajuste")).is_err());
    s.go("revise");
    s.at(parent.id, 2, TaskStatus::Completed).await;

    // Outro bot, ou outra mãe, não continua a execução.
    assert!(s.mgr.bot_run(outro, BotRunInput { continue_id: Some(run.id), ..ask("ajuste", parent.id) }).is_err());
    let other = s.submit("outra").await;
    assert!(s.mgr.bot_run(revisor, BotRunInput { continue_id: Some(run.id), ..ask("ajuste", other.id) }).is_err());

    let continued = s.mgr.bot_run(revisor, again("ajuste o teste")).unwrap();
    assert_eq!((continued.id, continued.turns), (run.id, 2));
    s.go("ajuste");
    let done = s.at(parent.id, 3, TaskStatus::Completed).await;
    assert_eq!(s.delivered(done.id), [vec![run.id], vec![run.id]]);
}
