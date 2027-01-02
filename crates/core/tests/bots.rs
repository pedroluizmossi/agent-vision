//! Cadastro de bots, execução manual e gatilhos automáticos.

mod provider;

use std::collections::HashMap;
use std::sync::Arc;
use av_core::bots::{events::PullFire, Bot, BotEventKind, BotInput, BotLinkInput, BotRunInput, BotTriggerInput, LinkEdit, PullRef, RunSource, TriggerAction, TriggerEvent};
use std::path::{Path, PathBuf};
use std::time::Duration;

use av_core::{AgentKind, Autonomy, Manager, ManagerError, PresetInput, Project, Store};
use av_core::manager::Opened;
use av_core::providers::pulls::RepoId;
use chrono::Utc;
use provider::Fake;
use uuid::Uuid;

fn fake_claude(body: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("av-test-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    av_fake_cli::sh(&dir.join("claude"), body)
}

fn manager() -> Manager {
    // As regras de endereço dos provedores, que dizem onde mora cada item.
    Fake::new();
    let bin = fake_claude(r#"echo '{"type":"result","subtype":"success","result":"ok"}'"#);
    Manager::with_binaries(Store::in_memory().unwrap(), HashMap::from([(AgentKind::ClaudeCode, bin)])).unwrap()
}

/// Uma pasta nova e canônica no temporário.
fn folder() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("av-bots-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    av_core::paths::canonicalize(&dir).unwrap()
}

/// Repositório com um commit na `main` e, se pedido, o remote `origin`.
fn repo(remote: Option<&str>) -> PathBuf {
    let dir = folder();
    let repo = git2::Repository::init(&dir).unwrap();
    repo.config().unwrap().set_bool("core.autocrlf", false).unwrap();
    repo.set_head("refs/heads/main").unwrap();
    std::fs::write(dir.join("README.md"), "O access token é válido por 24 horas.\n").unwrap();
    let mut index = repo.index().unwrap();
    index.add_path(Path::new("README.md")).unwrap();
    index.write().unwrap();
    let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
    let sig = git2::Signature::now("Teste", "teste@example.com").unwrap();
    repo.commit(Some("HEAD"), &sig, &sig, "primeiro", &tree, &[]).unwrap();
    if let Some(url) = remote {
        repo.remote("origin", url).unwrap();
    }
    dir
}

fn project(mgr: &Manager, dir: &Path, name: &str) -> Project {
    mgr.add_project(dir.to_str().unwrap(), Some(name.into())).unwrap()
}

fn link(from: Uuid, to: Uuid) -> BotLinkInput {
    BotLinkInput {
        id: None,
        name: String::new(),
        from_project: from,
        to_project: to,
        role: "portal".into(),
        read: vec!["content/**/*.md".into()],
        edit: LinkEdit::Propose,
        ceiling: Autonomy::Full,
        instructions: String::new(),
    }
}

/// O bot com estes vínculos: cada um é gravado no cadastro (com `id`, altera o que existe; sem, cria).
fn input(mgr: &Manager, name: &str, links: Vec<BotLinkInput>) -> BotInput {
    let link_ids = links.into_iter().map(|link| mgr.save_link(link.id, link).unwrap().id).collect();
    BotInput { name: name.into(), link_ids, ..BotInput::default() }
}

fn pull(number: u32) -> PullRef {
    PullRef::new(&RepoId { provider: "github".parse().unwrap(), host: "github.com".into(), owner: "acme".into(), repo: "api".into() }, number)
}

fn preset(mgr: &Manager, name: &str, autonomy: Autonomy) -> av_core::Preset {
    mgr.create_preset(PresetInput {
        name: name.into(),
        description: String::new(),
        agent: AgentKind::ClaudeCode,
        model: None,
        effort: None,
        autonomy,
        isolated: true,
        instructions: "Escreva em português claro.".into(),
        delegates_to: Vec::new(),
        mcp_servers: Vec::new(),
        plugin_tools: Vec::new(),
        connections: Vec::new(),
        skills: Vec::new(),
        avatar: None,
    })
    .unwrap()
}

/// Origem `acme/api` (com o remote do GitHub), destino `docs` e um bot ligando os dois.
struct Setup {
    mgr: Manager,
    source: Project,
    docs: Project,
    bot: Bot,
}

fn setup() -> Setup {
    let mgr = manager();
    let source = project(&mgr, &repo(Some("https://github.com/Acme/API.git")), "api");
    let docs = project(&mgr, &repo(None), "docs");
    let bot = mgr.save_bot(None, input(&mgr, "Documentação", vec![link(source.id, docs.id)])).unwrap();
    Setup { mgr, source, docs, bot }
}

fn is_invalid<T: std::fmt::Debug>(result: Result<T, ManagerError>) -> bool {
    matches!(result, Err(ManagerError::Invalid(_)))
}

#[test]
fn criar_editar_e_apagar_bot_ou_vinculo_avisa_quem_esta_olhando() {
    let Setup { mgr, source, docs, bot } = setup();
    let mut bus = mgr.subscribe();
    let mut told = || {
        let mut count = 0;
        while let Ok(msg) = bus.try_recv() {
            count += usize::from(matches!(msg, av_core::BusMessage::BotsChanged));
        }
        count
    };
    let other = mgr.save_bot(None, input(&mgr, "Release", vec![])).unwrap();
    assert_eq!(told(), 1, "criar");
    assert!(mgr.save_bot(None, input(&mgr, "Release", vec![])).is_err());
    assert_eq!(told(), 0, "o recusado não muda nada");
    mgr.save_bot(Some(other.id), BotInput { home_project: Some(docs.id), ..input(&mgr, "Release AV", vec![]) }).unwrap();
    assert_eq!(told(), 1, "editar");
    let free = mgr.save_link(None, link(docs.id, source.id)).unwrap();
    assert_eq!(told(), 1, "criar vínculo");
    mgr.delete_link(free.id).unwrap();
    assert_eq!(told(), 1, "apagar vínculo");
    mgr.remove_project(docs.id).unwrap();
    assert_eq!(told(), 1, "o projeto da casa sumiu do bot");
    mgr.delete_bot(bot.id).unwrap();
    assert_eq!(told(), 1, "apagar");
}

#[test]
fn cadastro_do_bot_confere_nome_presets_projetos_vinculos_e_padroes() {
    let Setup { mgr, source, docs, bot } = setup();
    assert_eq!(mgr.bots().unwrap(), vec![bot.clone()]);
    assert_eq!((bot.links.len(), bot.link_ids.clone()), (1, vec![bot.links[0].id]));
    assert_eq!(bot.links[0].read, vec!["content/**/*.md".to_owned()]);

    // Nome único sem caixa, e de 1 a 40 caracteres.
    assert!(matches!(mgr.save_bot(None, input(&mgr, "DOCUMENTAÇÃO", vec![])), Err(ManagerError::Conflict(_))));
    assert!(is_invalid(mgr.save_bot(None, input(&mgr, "  ", vec![]))));
    assert!(is_invalid(mgr.save_bot(None, input(&mgr, &"x".repeat(41), vec![]))));
    // Presets, projeto da casa e vínculos precisam existir; avatar conferido.
    let missing = Uuid::new_v4();
    let with_preset = BotInput { preset_id: Some(missing), ..input(&mgr, "Outro", vec![]) };
    assert!(matches!(mgr.save_bot(None, with_preset), Err(ManagerError::PresetNotFound(id)) if id == missing));
    let own_preset = BotInput { preset_id: Some(missing), ..input(&mgr, "Outro", vec![]) };
    assert!(matches!(mgr.save_bot(None, own_preset), Err(ManagerError::PresetNotFound(_))));
    let home = BotInput { home_project: Some(missing), ..input(&mgr, "Outro", vec![]) };
    assert!(matches!(mgr.save_bot(None, home), Err(ManagerError::ProjectNotFound(_))));
    assert!(is_invalid(mgr.save_bot(None, BotInput { link_ids: vec![missing], ..input(&mgr, "Outro", vec![]) })));
    let avatar = Some(av_core::Avatar::Art { id: "Coruja!".into() });
    assert!(is_invalid(mgr.save_bot(None, BotInput { avatar, ..input(&mgr, "Outro", vec![]) })));
    // Dois vínculos do mesmo par no mesmo bot não; o próprio repositório como destino sim.
    assert!(is_invalid(mgr.save_bot(None, input(&mgr, "Outro", vec![link(source.id, docs.id), link(source.id, docs.id)]))));
    mgr.save_bot(None, input(&mgr, "Próprio", vec![link(source.id, source.id)])).unwrap();
    // O vínculo confere projetos e padrões.
    assert!(matches!(mgr.save_link(None, link(source.id, missing)), Err(ManagerError::ProjectNotFound(_))));
    let bad_glob = BotLinkInput { read: vec!["../fora/**".into()], ..link(source.id, docs.id) };
    assert!(is_invalid(mgr.save_link(None, bad_glob)));
    let many = BotLinkInput { read: (0..33).map(|i| format!("docs{i}/**")).collect(), ..link(source.id, docs.id) };
    assert!(is_invalid(mgr.save_link(None, many)));
    assert!(is_invalid(mgr.save_link(None, BotLinkInput { name: "x".repeat(61), ..link(source.id, docs.id) })));
    assert!(matches!(mgr.save_link(Some(missing), link(source.id, docs.id)), Err(ManagerError::BotNotFound(_))));

    // Editar o vínculo vale para o bot; editar o bot mantém id e criação.
    let kept = BotLinkInput { id: Some(bot.links[0].id), role: "sdk".into(), name: "Portal".into(), ..link(source.id, docs.id) };
    let edited = mgr.save_bot(Some(bot.id), BotInput { paused: Some(true), ..input(&mgr, "Docs", vec![kept]) }).unwrap();
    assert_eq!((edited.id, edited.links[0].id, edited.links[0].role.as_str(), edited.paused), (bot.id, bot.links[0].id, "sdk", true));
    assert_eq!((edited.links[0].name.as_str(), edited.created_at), ("Portal", bot.created_at));
    assert_eq!(edited.triggers, Vec::new(), "bot novo começa sem gatilhos");

    // Apagar leva os pedidos junto; o vínculo fica (é cadastro próprio).
    let resumed = BotInput { paused: Some(false), ..input(&mgr, "Docs", vec![BotLinkInput { id: Some(bot.links[0].id), ..link(source.id, docs.id) }]) };
    assert!(!mgr.save_bot(Some(bot.id), resumed).unwrap().paused);
    mgr.delete_bot(bot.id).unwrap();
    assert!(matches!(mgr.bot(bot.id), Err(ManagerError::BotNotFound(_))));
    assert!(matches!(mgr.delete_bot(bot.id), Err(ManagerError::BotNotFound(_))));
    assert!(mgr.link(bot.links[0].id).is_ok());
}

#[test]
fn vinculo_em_uso_nao_apaga_e_editar_vale_para_todos_os_bots() {
    let Setup { mgr, source, docs, bot } = setup();
    let shared = bot.links[0].id;
    let other = mgr.save_bot(None, BotInput { link_ids: vec![shared], ..input(&mgr, "Revisor", vec![]) }).unwrap();
    let summary = mgr.links().unwrap();
    assert_eq!(summary.len(), 1);
    let users: Vec<&str> = summary[0].bots.iter().map(|b| b.name.as_str()).collect();
    assert_eq!(users, vec!["Documentação", "Revisor"]);

    // Em uso: recusado com os nomes dos bots.
    match mgr.delete_link(shared) {
        Err(e @ ManagerError::LinkInUse(_)) => {
            assert_eq!(e.code(), "link_in_use");
            assert!(e.to_string().contains("Documentação") && e.to_string().contains("Revisor"), "{e}");
        }
        other => panic!("esperava link_in_use: {other:?}"),
    }
    // Editar uma vez muda nos dois bots.
    mgr.save_link(Some(shared), BotLinkInput { role: "sdk".into(), ..link(source.id, docs.id) }).unwrap();
    assert_eq!(mgr.bot(bot.id).unwrap().links[0].role, "sdk");
    assert_eq!(mgr.bot(other.id).unwrap().links[0].role, "sdk");
    // Editar para um par que o bot já tem em outro vínculo é recusado.
    let second = mgr.save_link(None, link(source.id, source.id)).unwrap();
    mgr.save_bot(Some(other.id), BotInput { link_ids: vec![shared, second.id], ..input(&mgr, "Revisor", vec![]) }).unwrap();
    assert!(is_invalid(mgr.save_link(Some(second.id), link(source.id, docs.id))));

    // Sem uso, apaga.
    mgr.save_bot(Some(other.id), BotInput { link_ids: vec![], ..input(&mgr, "Revisor", vec![]) }).unwrap();
    mgr.delete_link(second.id).unwrap();
    assert!(matches!(mgr.link(second.id), Err(ManagerError::BotNotFound(_))));
    assert!(matches!(mgr.delete_link(second.id), Err(ManagerError::BotNotFound(_))));
}

async fn wait_settled(mgr: &Manager, id: Uuid) {
    let mut rx = mgr.subscribe();
    tokio::time::timeout(Duration::from_secs(10), async {
        while !mgr.get_task(id).unwrap().status.is_settled() {
            let _ = rx.recv().await;
        }
    })
    .await
    .expect("tarefa não terminou a tempo");
}

#[tokio::test]
async fn execucao_do_bot_leva_missao_vinculos_e_meta_e_pausado_so_aceita_o_pedido_manual() {
    let Setup { mgr, source, docs, bot } = setup();
    mgr.update_project(source.id, None, Some("Use o glossário da API.".into()), None).unwrap();
    let writer = preset(&mgr, "Redator", Autonomy::Full);
    let general = BotInput {
        description: "Revisa o que muda na API.".into(),
        preset_id: Some(writer.id),
        instructions: "Confira se a documentação acompanha a API.".into(),
        home_project: Some(source.id),
        link_ids: bot.link_ids.clone(),
        paused: Some(true),
        ..input(&mgr, "Documentação", vec![])
    };
    let bot = mgr.save_bot(Some(bot.id), general).unwrap();

    // Pausado: a agenda e os eventos são recusados; o pedido manual vale.
    let scheduled = BotRunInput { source: RunSource::Schedule, schedule_id: Some(Uuid::new_v4()), ..BotRunInput::default() };
    assert!(is_invalid(mgr.bot_run(bot.id, scheduled.clone())));
    let paused = mgr.save_bot(Some(bot.id), BotInput { paused: Some(false), link_ids: bot.link_ids.clone(), preset_id: Some(writer.id),
        instructions: bot.instructions.clone(), home_project: Some(source.id), ..input(&mgr, "Documentação", vec![]) }).unwrap();
    assert!(!paused.paused);

    let task = mgr.bot_run(bot.id, scheduled.clone()).unwrap();
    assert_eq!(task.spec.cwd, source.path);
    assert_eq!(task.spec.preset_id, Some(writer.id));
    assert_eq!(task.spec.autonomy, Autonomy::Full);
    assert_eq!(task.title.as_deref(), Some("Documentação: execução agendada"));
    assert_eq!(task.meta.get("bot.id"), Some(&bot.id.to_string()));
    assert_eq!(task.meta.get("bot.name").map(String::as_str), Some("Documentação"));
    assert_eq!(task.meta.get("bot.source").map(String::as_str), Some("schedule"));
    assert_eq!(task.meta.get("schedule.id"), scheduled.schedule_id.map(|id| id.to_string()).as_ref());
    let instructions = task.spec.instructions.clone().unwrap();
    let order = ["Escreva em português claro.", "Confira se a documentação acompanha a API.", "### Projetos vinculados", "Use o glossário da API."];
    let at: Vec<usize> = order.iter().map(|text| instructions.find(text).unwrap_or_else(|| panic!("sem {text}: {instructions}"))).collect();
    assert!(at.windows(2).all(|w| w[0] < w[1]), "preset, missão, vínculos e projeto, nessa ordem: {instructions}");
    assert!(instructions.contains(&docs.path) && instructions.contains("leia só: `content/**/*.md`"), "{instructions}");
    assert!(instructions.contains("propor a edição"), "{instructions}");
    // Um vínculo pode ter a lista de leitura vazia.
    let link = bot.links[0].clone();
    let open = BotLinkInput { id: Some(link.id), read: Vec::new(), ..link_input_of(&link) };
    mgr.save_link(Some(link.id), open).unwrap();
    let free_run = mgr.bot_run(bot.id, scheduled.clone()).unwrap();
    let free = free_run.spec.instructions.clone().unwrap();
    assert!(free.contains(&docs.path) && !free.contains("leia só") && !free.contains(".mdx"), "{free}");
    // Reenviar com o preset recompõe as instruções e mantém o bloco do bot, uma vez.
    let again = mgr.prepare_spec_for_tests(task.spec.clone()).unwrap().instructions.unwrap();
    assert_eq!(again.matches(av_core::bots::BOT_BLOCK_START).count(), 1, "{again}");
    assert!(again.contains("Confira se a documentação acompanha a API."));

    let editor = preset(&mgr, "Editor", Autonomy::Full);
    mgr.save_bot(Some(bot.id), BotInput { preset_id: Some(editor.id), link_ids: bot.link_ids.clone(),
        instructions: bot.instructions.clone(), home_project: Some(source.id), ..input(&mgr, "Documentação", vec![]) }).unwrap();

    // Pedido manual com projeto, {{bot.name}}/{{project.name}} e envio idempotente.
    let manual = BotRunInput {
        prompt: "Resuma o que {{bot.name}} achou em {{project.name}}\nmais detalhes".into(),
        project_id: Some(docs.id),
        client_ref: Some("pedido-1".into()),
        ..BotRunInput::default()
    };
    let first = mgr.bot_run(bot.id, manual.clone()).unwrap();
    assert_eq!(first.spec.prompt, "Resuma o que Documentação achou em docs\nmais detalhes");
    assert_eq!((first.spec.cwd.as_str(), first.spec.autonomy), (docs.path.as_str(), Autonomy::Full));
    assert_eq!(first.title.as_deref(), Some("Documentação: Resuma o que Documentação achou em docs"));
    assert_eq!(first.meta.get("bot.source").map(String::as_str), Some("manual"));
    assert_eq!(mgr.bot_run(bot.id, manual).unwrap().id, first.id, "o mesmo client_ref devolve a mesma tarefa");

    let runs: Vec<Uuid> = mgr.bot_runs(bot.id, 10).unwrap().iter().map(|t| t.id).collect();
    assert_eq!(runs, vec![first.id, free_run.id, task.id], "mais recentes primeiro");
    assert!(matches!(mgr.bot_runs(Uuid::new_v4(), 10), Err(ManagerError::BotNotFound(_))));
    let summary = mgr.bot_summaries().unwrap();
    assert_eq!(summary[0].last_run, Some(first.created_at));

    // Sem missão e sem pedido não há o que fazer; sem projeto, também não.
    let bare = mgr.save_bot(None, input(&mgr, "Vazio", vec![])).unwrap();
    assert!(is_invalid(mgr.bot_run(bare.id, BotRunInput { project_id: Some(source.id), ..BotRunInput::default() })));
    assert!(is_invalid(mgr.bot_run(bare.id, BotRunInput { prompt: "Oi".into(), ..BotRunInput::default() })));
    for id in [task.id, first.id] {
        wait_settled(&mgr, id).await;
    }
}

/// Um projeto `api` (remote `acme/api`) e `docs`, num banco em arquivo, com o provedor falso e um bot com gatilhos de
/// Os gatilhos pull_opened e pull_updated abrem execuções.
struct Triggered {
    db: PathBuf,
    fake: Fake,
    bot: Bot,
    bin: PathBuf,
}

const LIST_OPEN: &str = "pulls/list open";

fn triggered() -> (Manager, Triggered) {
    triggered_with(av_core::Limits::default())
}

fn triggered_with(limits: av_core::Limits) -> (Manager, Triggered) {
    let db = folder().join("av.db");
    let bin = fake_claude(r#"echo '{"type":"result","subtype":"success","result":"ok"}'"#);
    let mgr = Manager::with_limits(Store::open(&db).unwrap(), HashMap::from([(AgentKind::ClaudeCode, bin.clone())]), limits).unwrap();
    let fake = Fake::new();
    mgr.providers().set_host(Arc::new(fake.clone()));
    let api = project(&mgr, &repo(Some("https://github.com/acme/api.git")), "api");
    let docs = project(&mgr, &repo(None), "docs");
    let trigger = |event, action, prompt: &str| BotTriggerInput { id: None, event, enabled: None, action, prompt: prompt.into(), source: None, workflow: None };
    let bot = mgr
        .save_bot(None, BotInput {
            instructions: "Revise PRs.".into(),
            triggers: vec![
                trigger(TriggerEvent::PullOpened, TriggerAction::Run, "Revise {{pull.repo}}#{{pull.number}}: {{pull.title}}"),
                trigger(TriggerEvent::PullUpdated, TriggerAction::Run, ""),
            ],
            ..input(&mgr, "Revisor", vec![link(api.id, docs.id)])
        })
        .unwrap();
    (mgr, Triggered { db, fake, bot, bin })
}

fn open_pulls(fake: &Fake, pulls: &[(u32, char)]) {
    let list: Vec<serde_json::Value> = pulls.iter().map(|(n, sha)| provider::pull(*n, "x", &sha.to_string().repeat(40))).collect();
    fake.respond(LIST_OPEN, serde_json::json!({ "pulls": list }));
}

/// (evento, ação, número) do que disparou.
fn fired(fires: &[PullFire]) -> Vec<(TriggerEvent, u32)> {
    fires.iter().map(|f| (f.event, f.pull.number)).collect()
}

#[tokio::test]
async fn gatilhos_de_pr_nao_disparam_na_primeira_volta_e_disparam_uma_vez_cada() {
    let (mgr, t) = triggered();
    // Primeira volta: os PRs que já estavam abertos só ficam registrados.
    open_pulls(&t.fake, &[(1, 'a'), (2, 'b')]);
    assert!(mgr.bot_watch_pulls(t.bot.id).await.unwrap().is_empty());
    assert!(mgr.bot_runs(t.bot.id, 10).unwrap().is_empty());

    // PR novo: dispara os dois gatilhos de `pull_opened`, uma vez.
    open_pulls(&t.fake, &[(1, 'a'), (2, 'b'), (3, 'c')]);
    let fires = mgr.bot_watch_pulls(t.bot.id).await.unwrap();
    assert_eq!(fired(&fires), vec![(TriggerEvent::PullOpened, 3)]);
    let Ok(Opened::Task(task)) = &fires[0].outcome else { panic!("{:?}", fires[0].outcome) };
    // O título do PR é de terceiros: no pedido, só uma referência, e o texto cercado como dado não confiável.
    assert!(task.spec.prompt.starts_with("Revise acme/api#3: (título do PR acme/api#3, nos dados abaixo)"), "{}", task.spec.prompt);
    assert!(task.spec.prompt.contains("não confiável") && task.spec.prompt.ends_with("```text\ntítulo: PR 3\n```"), "{}", task.spec.prompt);
    assert_eq!(task.title.as_deref(), Some("Revisor: PR aberto acme/api#3"));
    assert_eq!(task.spec.autonomy, Autonomy::Full);
    assert_eq!(task.meta.get("bot.source").map(String::as_str), Some("pull_opened"));
    assert_eq!(task.meta.get("bot.pull").map(String::as_str), Some("https://github.com/acme/api/pull/3"));
    assert_eq!(task.client_ref.as_deref(), Some(format!("bot:{}:{}:3:{}", t.bot.id, t.bot.triggers[0].id, "c".repeat(12)).as_str()));
    assert!(task.spec.instructions.as_deref().unwrap().contains("Disparada por um PR aberto"));
    assert!(mgr.bot_watch_pulls(t.bot.id).await.unwrap().is_empty(), "o mesmo PR não dispara de novo");

    // Commit novo num PR visto: só `pull_updated`.
    open_pulls(&t.fake, &[(1, 'd'), (2, 'b'), (3, 'c')]);
    let fires = mgr.bot_watch_pulls(t.bot.id).await.unwrap();
    assert_eq!(fired(&fires), vec![(TriggerEvent::PullUpdated, 1)]);
    let Ok(Opened::Task(updated)) = &fires[0].outcome else { panic!("{:?}", fires[0].outcome) };
    assert!(updated.spec.prompt.starts_with("Cumpra a missão descrita nas instruções para este PR."), "{}", updated.spec.prompt);
    assert_eq!(updated.title.as_deref(), Some("Revisor: commit novo no PR acme/api#1"));
    let events = mgr.bot_events(t.bot.id, 50).unwrap();
    assert_eq!(events.iter().filter(|e| e.kind == BotEventKind::TriggerFired).count(), 2);

    // Reiniciar o daemon não dispara de novo o que já foi visto.
    let runs = mgr.bot_runs(t.bot.id, 10).unwrap();
    for run in &runs {
        wait_settled(&mgr, run.id).await;
    }
    drop(mgr);
    let mgr = Manager::with_binaries(Store::open(&t.db).unwrap(), HashMap::from([(AgentKind::ClaudeCode, t.bin.clone())])).unwrap();
    mgr.providers().set_host(Arc::new(t.fake.clone()));
    assert!(mgr.bot_watch_pulls(t.bot.id).await.unwrap().is_empty());
    assert_eq!(mgr.bot_runs(t.bot.id, 10).unwrap().len(), runs.len());

    // Desligar esquece o que viu já ao salvar: religar antes da volta seguinte recomeça pela primeira volta.
    let edit = |enabled: bool, link_ids: Vec<Uuid>| BotInput {
        instructions: "Revise PRs.".into(),
        link_ids,
        triggers: t.bot.triggers.iter().map(|tr| BotTriggerInput { id: Some(tr.id), event: tr.event, enabled: Some(enabled), action: tr.action, prompt: tr.prompt.clone(), source: None, workflow: None }).collect(),
        ..BotInput { name: "Revisor".into(), ..BotInput::default() }
    };
    mgr.save_bot(Some(t.bot.id), edit(false, t.bot.link_ids.clone())).unwrap();
    open_pulls(&t.fake, &[(1, 'd'), (2, 'b'), (3, 'c'), (4, 'e')]);
    mgr.save_bot(Some(t.bot.id), edit(true, t.bot.link_ids.clone())).unwrap();
    assert!(mgr.bot_watch_pulls(t.bot.id).await.unwrap().is_empty(), "o PR 4 abriu com o gatilho desligado");
    open_pulls(&t.fake, &[(1, 'd'), (2, 'b'), (3, 'c'), (4, 'e'), (5, 'f')]);
    assert_eq!(fired(&mgr.bot_watch_pulls(t.bot.id).await.unwrap()).iter().map(|f| f.1).collect::<Vec<_>>(), vec![5]);

    // Tirar o vínculo esquece o repositório: devolvido, recomeça pela primeira volta (não dispara pelo passado).
    mgr.save_bot(Some(t.bot.id), edit(true, Vec::new())).unwrap();
    assert!(mgr.bot_watch_pulls(t.bot.id).await.unwrap().is_empty());
    open_pulls(&t.fake, &[(1, 'd'), (2, 'b'), (3, 'c'), (4, 'e'), (5, 'f'), (6, '9')]);
    mgr.save_bot(Some(t.bot.id), edit(true, t.bot.link_ids.clone())).unwrap();
    assert!(mgr.bot_watch_pulls(t.bot.id).await.unwrap().is_empty(), "o PR 6 abriu sem o vínculo");
    open_pulls(&t.fake, &[(1, 'd'), (2, 'b'), (3, 'c'), (4, 'e'), (5, 'f'), (6, '9'), (7, '8')]);
    assert_eq!(fired(&mgr.bot_watch_pulls(t.bot.id).await.unwrap()).iter().map(|f| f.1).collect::<Vec<_>>(), vec![7]);
    for run in mgr.bot_runs(t.bot.id, 20).unwrap() {
        wait_settled(&mgr, run.id).await;
    }
}

#[tokio::test]
async fn trocar_o_gatilho_para_pr_mesclado_abre_uma_execucao_propria_no_merge() {
    let (mgr, t) = triggered();
    open_pulls(&t.fake, &[(1, 'a')]);
    assert!(mgr.bot_watch_pulls(t.bot.id).await.unwrap().is_empty());
    open_pulls(&t.fake, &[(1, 'a'), (3, 'c')]);
    let fires = mgr.bot_watch_pulls(t.bot.id).await.unwrap();
    let Ok(Opened::Task(opened)) = &fires[0].outcome else { panic!("{:?}", fires[0].outcome) };
    wait_settled(&mgr, opened.id).await;

    // O mesmo gatilho passa a ser "PR mesclado"; o PR 3 entra sem commit novo.
    let merged = BotTriggerInput { id: Some(t.bot.triggers[0].id), event: TriggerEvent::PullMerged, enabled: Some(true), action: TriggerAction::Run, prompt: "Resuma o merge".into(), source: None, workflow: None };
    mgr.save_bot(Some(t.bot.id), BotInput { name: "Revisor".into(), instructions: "Revise PRs.".into(), link_ids: t.bot.link_ids.clone(), triggers: vec![merged], ..BotInput::default() }).unwrap();
    assert!(mgr.bot_watch_pulls(t.bot.id).await.unwrap().is_empty(), "primeira volta do evento novo");
    open_pulls(&t.fake, &[(1, 'a')]);
    t.fake.respond("pulls/list merged", serde_json::json!({ "pulls": [provider::pull(3, "x", &"c".repeat(40))] }));
    let fires = mgr.bot_watch_pulls(t.bot.id).await.unwrap();
    assert_eq!(fired(&fires), vec![(TriggerEvent::PullMerged, 3)]);
    let Ok(Opened::Task(run)) = &fires[0].outcome else { panic!("{:?}", fires[0].outcome) };
    assert_ne!(run.id, opened.id, "o merge não é a execução de quando o PR abriu");
    assert!(run.spec.prompt.starts_with("Resuma o merge"), "{}", run.spec.prompt);
    wait_settled(&mgr, run.id).await;
}

#[tokio::test]
async fn execucao_sem_ninguem_olhando_fica_abaixo_do_teto_dos_vinculos_e_do_projeto() {
    let Setup { mgr, source, docs, bot } = setup();
    let full = preset(&mgr, "Livre", Autonomy::Full);
    let save = |link_ids: Vec<Uuid>| {
        mgr.save_bot(Some(bot.id), BotInput { preset_id: Some(full.id), instructions: "Revise.".into(), home_project: Some(source.id), link_ids, ..input(&mgr, "Documentação", vec![]) }).unwrap()
    };
    let scheduled = || BotRunInput { source: RunSource::Schedule, ..BotRunInput::default() };
    let from_pull = || BotRunInput { source: RunSource::PullOpened, pull: Some(pull(9)), ..BotRunInput::default() };
    let mut ids = Vec::new();
    let mut run = |input: BotRunInput| {
        let task = mgr.bot_run(bot.id, input).unwrap();
        ids.push(task.id);
        task.spec.autonomy
    };

    // Sem vínculo nem teto: a agenda e o evento de PR rodam como o preset.
    save(Vec::new());
    assert_eq!(run(scheduled()), Autonomy::Full);
    assert_eq!(run(from_pull()), Autonomy::Full);
    assert_eq!(run(BotRunInput { prompt: "Oi".into(), ..BotRunInput::default() }), Autonomy::Full, "o pedido manual é do usuário");
    // O vínculo mais restritivo vale.
    let strict = mgr.save_link(None, BotLinkInput { ceiling: Autonomy::ReadOnly, ..link(source.id, source.id) }).unwrap();
    save(vec![bot.links[0].id, strict.id]);
    assert_eq!(run(scheduled()), Autonomy::ReadOnly);
    // O teto do projeto onde roda também.
    save(vec![bot.links[0].id]);
    assert_eq!(run(scheduled()), Autonomy::Full);
    mgr.set_terminal_delegation(source.id, Some(Autonomy::ReadOnly)).unwrap();
    assert_eq!(run(scheduled()), Autonomy::ReadOnly);
    let _ = docs;
    for id in ids {
        wait_settled(&mgr, id).await;
    }
}

#[tokio::test]
async fn gatilho_pausado_ou_com_o_provedor_falhando_nao_dispara() {
    let (mgr, t) = triggered();
    // O provedor falha: nada dispara nem fica registrado.
    t.fake.fail(LIST_OPEN, av_core::integrations::IntegrationError::Service("502".into()));
    assert!(mgr.bot_watch_pulls(t.bot.id).await.unwrap().is_empty());
    open_pulls(&t.fake, &[(1, 'a')]);
    assert!(mgr.bot_watch_pulls(t.bot.id).await.unwrap().is_empty(), "primeira volta de verdade");
    // Pausado: não lê o GitHub.
    let paused = BotInput {
        paused: Some(true),
        instructions: "Revise PRs.".into(),
        link_ids: t.bot.link_ids.clone(),
        triggers: t.bot.triggers.iter().map(|tr| BotTriggerInput { id: Some(tr.id), event: tr.event, enabled: Some(true), action: tr.action, prompt: tr.prompt.clone(), source: None, workflow: None }).collect(),
        ..BotInput { name: "Revisor".into(), ..BotInput::default() }
    };
    mgr.save_bot(Some(t.bot.id), paused).unwrap();
    let calls = t.fake.calls().len();
    open_pulls(&t.fake, &[(1, 'a'), (2, 'b')]);
    assert!(mgr.bot_watch_pulls(t.bot.id).await.unwrap().is_empty());
    assert_eq!(t.fake.calls().len(), calls);
}

#[test]
fn apagar_preset_ou_projeto_tira_a_referencia_dos_bots() {
    let Setup { mgr, bot, .. } = setup();
    let own = preset(&mgr, "Do bot", Autonomy::Full);
    let home_dir = folder();
    let home = project(&mgr, &home_dir, "casa");
    let link_ids = bot.link_ids.clone();
    let input = BotInput {
        name: bot.name.clone(),
        preset_id: Some(own.id),
        home_project: Some(home.id),
        link_ids,
        ..BotInput::default()
    };
    mgr.save_bot(Some(bot.id), input.clone()).unwrap();

    mgr.delete_preset(own.id).unwrap();
    mgr.remove_project(home.id).unwrap();
    let saved = mgr.bot(bot.id).unwrap();
    assert_eq!((saved.preset_id, saved.home_project), (None, None));
    // O bot continua salvável (pausar, editar) sem as referências que sumiram.
    let again = BotInput { preset_id: None, home_project: None, paused: Some(true), ..input };
    assert!(mgr.save_bot(Some(bot.id), again).unwrap().paused);
}

/// Uma tarefa que falhou na pasta, como o barramento a entrega.
fn failed_task(cwd: &str) -> av_core::Task {
    serde_json::from_value(serde_json::json!({
        "id": Uuid::new_v4(), "agent": "claude_code", "prompt": "Corrija o login", "cwd": cwd, "status": "failed",
        "created_at": Utc::now(), "summary": "a CLI saiu com código 1",
    }))
    .unwrap()
}

/// Um item de um board, criado em `created` (RFC 3339) ou sem data.
fn board_item(id: &str, created: Option<String>) -> av_core::integrations::WorkItem {
    serde_json::from_value(serde_json::json!({
        "provider": "github", "id": id, "title": format!("Item {id}"), "kind": null, "state": "open",
        "url": format!("https://github.com/acme/api/issues/{id}"), "labels": [], "assignees": [], "updated_at": null,
        "body": null, "created_at": created,
    }))
    .unwrap()
}

/// `minutes` minutos a partir de agora, em RFC 3339.
fn at(minutes: i64) -> Option<String> {
    Some((Utc::now() + chrono::Duration::minutes(minutes)).to_rfc3339())
}

fn event_trigger(event: TriggerEvent, prompt: &str) -> BotTriggerInput {
    BotTriggerInput { id: None, event, enabled: None, action: TriggerAction::Run, prompt: prompt.into(), source: None, workflow: None }
}

#[test]
fn automacoes_contam_so_o_que_ainda_vai_acontecer_sozinho() {
    use av_core::schedules::{Recurrence, ScheduleInput, ScheduleTarget};
    let Setup { mgr, source, bot, .. } = setup();
    assert_eq!(mgr.automations().unwrap(), 0, "um bot sem gatilho só responde a quem o chama");
    let input = |paused, enabled| BotInput {
        home_project: Some(source.id),
        link_ids: bot.link_ids.clone(),
        paused: Some(paused),
        triggers: vec![BotTriggerInput { enabled: Some(enabled), ..event_trigger(TriggerEvent::TaskFailed, "") }],
        ..BotInput { name: "Investigador".into(), ..BotInput::default() }
    };
    for (paused, enabled, count) in [(false, true, 1), (true, true, 0), (false, false, 0)] {
        mgr.save_bot(Some(bot.id), input(paused, enabled)).unwrap();
        assert_eq!(mgr.automations().unwrap(), count, "pausado: {paused}, gatilho ligado: {enabled}");
    }
    let schedule = |enabled| ScheduleInput {
        name: "Relatório".into(),
        enabled: Some(enabled),
        recurrence: Recurrence::Interval { minutes: 60 },
        target: ScheduleTarget::Task { project_id: source.id, preset_id: None, prompt: "Resuma.".into() },
        catch_up: None,
        skip_if_running: None,
    };
    let saved = mgr.save_schedule(None, schedule(true)).unwrap();
    assert_eq!(mgr.automations().unwrap(), 1);
    mgr.save_schedule(Some(saved.id), schedule(false)).unwrap();
    assert_eq!(mgr.automations().unwrap(), 0, "o agendamento desligado");
}

#[tokio::test]
async fn tarefa_que_falha_dispara_uma_vez_no_projeto_dela_e_nunca_por_tarefa_de_bot_ou_subtarefa() {
    let Setup { mgr, source, docs, bot } = setup();
    let other = project(&mgr, &repo(None), "outro");
    let full = preset(&mgr, "Livre", Autonomy::Full);
    let input = BotInput {
        preset_id: Some(full.id),
        home_project: Some(source.id),
        link_ids: bot.link_ids.clone(),
        triggers: vec![event_trigger(TriggerEvent::TaskFailed, "Investigue {{task.title}} ({{task.id}}) em {{project.name}}: {{task.error}}")],
        ..BotInput { name: "Investigador".into(), ..BotInput::default() }
    };
    let bot = mgr.save_bot(Some(bot.id), input.clone()).unwrap();

    // Falhou no destino de um vínculo: a execução roda ali, com os dados cercados.
    let failed = failed_task(&docs.path);
    let fires = mgr.bot_task_failed(&failed).unwrap();
    assert_eq!(fires.len(), 1);
    let Ok(Opened::Task(run)) = &fires[0].outcome else { panic!("{:?}", fires[0].outcome) };
    assert_eq!((run.spec.cwd.as_str(), run.spec.autonomy), (docs.path.as_str(), Autonomy::Full));
    let short = &failed.id.to_string()[..8];
    assert_eq!(run.title.as_deref(), Some(format!("Investigador: tarefa que falhou {short}").as_str()));
    assert_eq!(run.meta.get("bot.source").map(String::as_str), Some("task_failed"));
    assert_eq!(run.meta.get("bot.task"), Some(&failed.id.to_string()));
    assert_eq!(run.client_ref.as_deref(), Some(format!("bot:{}:{}:task:{}", bot.id, bot.triggers[0].id, failed.id).as_str()));
    let expected = format!("Investigue (título da tarefa, nos dados abaixo) ({}) em docs: (erro da tarefa, nos dados abaixo)", failed.id);
    assert!(run.spec.prompt.starts_with(&expected), "{}", run.spec.prompt);
    assert!(run.spec.prompt.contains("título: Corrija o login") && run.spec.prompt.contains("a CLI saiu com código 1"), "{}", run.spec.prompt);
    assert!(run.spec.instructions.as_deref().unwrap().contains("Disparada pela falha da tarefa"));

    // Uma vez por tarefa: de novo, nada abre nem vai para o histórico.
    assert!(mgr.bot_task_failed(&failed).unwrap().is_empty());
    // A tarefa aberta por um bot, a subtarefa e a de um projeto fora do alcance não disparam.
    let mut by_bot = failed_task(&source.path);
    by_bot.meta.insert("bot.id".into(), Uuid::new_v4().to_string());
    assert!(mgr.bot_task_failed(&by_bot).unwrap().is_empty());
    let child = av_core::Task { parent_id: Some(Uuid::new_v4()), ..failed_task(&source.path) };
    assert!(mgr.bot_task_failed(&child).unwrap().is_empty());
    assert!(mgr.bot_task_failed(&failed_task(&other.path)).unwrap().is_empty());
    // A própria execução do bot, se falhar, também não (seria um laço).
    let mut own = mgr.get_task(run.id).unwrap();
    own.status = av_core::TaskStatus::Failed;
    assert!(mgr.bot_task_failed(&own).unwrap().is_empty());
    // Bot pausado, não.
    mgr.save_bot(Some(bot.id), BotInput { paused: Some(true), ..input }).unwrap();
    assert!(mgr.bot_task_failed(&failed_task(&source.path)).unwrap().is_empty());

    let events = mgr.bot_events(bot.id, 50).unwrap();
    assert_eq!(events.iter().filter(|e| e.kind == BotEventKind::TriggerFired).count(), 1);
    assert_eq!(mgr.bot_runs(bot.id, 10).unwrap().len(), 1);
    wait_settled(&mgr, run.id).await;
}

#[tokio::test]
async fn evento_de_plugin_dispara_uma_vez_por_chave_so_o_bot_que_o_escolheu() {
    use av_core::bots::PluginTrigger;
    use av_core::bots::events::PluginEvent;
    let Setup { mgr, source, docs, bot } = setup();
    let other = project(&mgr, &repo(None), "outro");
    let chosen = |plugin: &str, trigger: &str| BotTriggerInput {
        source: Some(PluginTrigger { plugin: plugin.into(), trigger: trigger.into() }),
        ..event_trigger(TriggerEvent::PluginEvent, "Investigue {{event.name}} em {{project.name}}: {{event.title}}")
    };
    let input = |trigger| BotInput {
        home_project: Some(source.id),
        link_ids: bot.link_ids.clone(),
        triggers: vec![trigger],
        ..BotInput { name: "Plantão".into(), ..BotInput::default() }
    };
    // Sem dizer qual evento, com um id fora do formato ou com origem num gatilho que não é de plugin: recusado.
    let loose = BotTriggerInput { source: chosen("sentry", "alert").source, ..event_trigger(TriggerEvent::TaskFailed, "") };
    for bad in [event_trigger(TriggerEvent::PluginEvent, ""), chosen("Sentry", "alert"), loose] {
        assert!(mgr.save_bot(Some(bot.id), input(bad)).is_err());
    }
    let saved = mgr.save_bot(Some(bot.id), input(chosen("sentry", "alert"))).unwrap();
    let event = PluginEvent {
        plugin: "sentry".into(), trigger: "alert".into(), label: "Sentry: Alerta novo".into(), key: "42".into(),
        title: "Login quebrou".into(), url: "https://sentry.io/42".into(), ..PluginEvent::default()
    };
    let fires = mgr.bot_plugin_event(&event).unwrap();
    let Ok(Opened::Task(run)) = &fires[0].outcome else { panic!("{:?}", fires[0].outcome) };
    assert_eq!((fires.len(), run.spec.cwd.as_str()), (1, source.path.as_str()), "sem projeto, roda na casa");
    assert_eq!(run.title.as_deref(), Some("Plantão: Sentry: Alerta novo"));
    assert!(run.spec.prompt.starts_with("Investigue Sentry: Alerta novo em ") && run.spec.prompt.contains("título: Login quebrou"), "{}", run.spec.prompt);
    let meta = |key: &str| run.meta.get(key).map(String::as_str);
    assert_eq!((meta("bot.source"), meta("bot.plugin"), meta("bot.plugin_url")), (Some("plugin_event"), Some("sentry"), Some("https://sentry.io/42")));

    assert!(mgr.bot_plugin_event(&event).unwrap().is_empty(), "o mesmo alerta não abre outra");
    let other_key = |key: &str, change: PluginEvent| PluginEvent { key: key.into(), ..change };
    assert!(mgr.bot_plugin_event(&other_key("1", PluginEvent { trigger: "outro".into(), ..event.clone() })).unwrap().is_empty());
    assert!(mgr.bot_plugin_event(&other_key("2", PluginEvent { project: Some(other.id), ..event.clone() })).unwrap().is_empty(), "fora do alcance");
    let fires = mgr.bot_plugin_event(&other_key("3", PluginEvent { project: Some(docs.id), ..event.clone() })).unwrap();
    assert_eq!(fires[0].outcome.as_ref().unwrap().task().unwrap().spec.cwd, docs.path);
    mgr.save_bot(Some(bot.id), BotInput { paused: Some(true), triggers: saved.triggers.iter().map(|t| BotTriggerInput { id: Some(t.id), ..chosen("sentry", "alert") }).collect(), ..input(chosen("sentry", "alert")) }).unwrap();
    assert!(mgr.bot_plugin_event(&other_key("4", event)).unwrap().is_empty(), "pausado");
    for run in mgr.bot_runs(bot.id, 10).unwrap() {
        wait_settled(&mgr, run.id).await;
    }
}

#[tokio::test]
async fn item_novo_dispara_so_por_item_criado_depois_da_primeira_leitura_e_uma_vez() {
    let Setup { mgr, source, docs, bot } = setup();
    let other = project(&mgr, &repo(None), "outro");
    let input = BotInput {
        instructions: "Faça a triagem.".into(),
        link_ids: bot.link_ids.clone(),
        triggers: vec![event_trigger(TriggerEvent::WorkItemAdded, "Triagem de {{item.provider}} {{item.id}} ({{item.url}}): {{item.title}}")],
        ..BotInput { name: "Triagem".into(), ..BotInput::default() }
    };
    let bot = mgr.save_bot(Some(bot.id), input.clone()).unwrap();
    let board = "github:acme/api";
    // O board é visto por um projeto fora do alcance e pelo destino do vínculo.
    let projects = [other.id, docs.id];

    // A primeira leitura só registra, mesmo com item recente.
    let first = [board_item("1", at(-600)), board_item("2", None), board_item("9", at(5))];
    assert!(mgr.bot_work_board(board, &projects, &first).unwrap().is_empty());
    // Depois: o criado agora e o sem data nunca visto disparam; o antigo que entrou na janela da lista e o já visto, não.
    let second = [
        board_item("1", at(-600)),
        board_item("3", at(5)),
        board_item("4", Some("2020-01-01T00:00:00Z".into())),
        board_item("5", None),
        board_item("9", at(5)),
    ];
    let fires = mgr.bot_work_board(board, &projects, &second).unwrap();
    let subjects: Vec<&str> = fires.iter().map(|f| f.subject.as_str()).collect();
    assert_eq!(subjects, ["github #3", "github #5"]);
    let Ok(Opened::Task(run)) = &fires[0].outcome else { panic!("{:?}", fires[0].outcome) };
    assert_eq!((run.spec.cwd.as_str(), run.spec.autonomy), (docs.path.as_str(), Autonomy::Full));
    assert_eq!(run.title.as_deref(), Some("Triagem: item novo github #3"));
    assert!(run.spec.prompt.starts_with("Triagem de github 3 (https://github.com/acme/api/issues/3): (título do item github #3, nos dados abaixo)"), "{}", run.spec.prompt);
    assert!(run.spec.prompt.contains("não confiável") && run.spec.prompt.contains("título: Item 3"), "{}", run.spec.prompt);
    assert_eq!(run.meta.get("bot.source").map(String::as_str), Some("work_item_added"));
    assert_eq!((run.meta.get("bot.item_provider").map(String::as_str), run.meta.get("bot.item_id").map(String::as_str)), (Some("github"), Some("3")));
    assert_eq!(run.spec.related.len(), 1);

    // Uma vez por item, mesmo que ele saia e volte para a lista; reiniciar não muda nada (o visto fica no banco).
    assert!(mgr.bot_work_board(board, &projects, &[board_item("1", at(-600))]).unwrap().is_empty());
    assert!(mgr.bot_work_board(board, &projects, &second).unwrap().is_empty());
    // Board de projeto fora do alcance: nada.
    assert!(mgr.bot_work_board("github:outro/repo", &[other.id], &[board_item("7", at(5))]).unwrap().is_empty());

    // Desligar e ligar de novo recomeça pela primeira leitura; com o board da casa, roda na casa.
    let triggers = |enabled: bool| bot.triggers.iter().map(|t| BotTriggerInput { id: Some(t.id), enabled: Some(enabled), event: t.event, action: t.action, prompt: t.prompt.clone(), source: None, workflow: None }).collect();
    mgr.save_bot(Some(bot.id), BotInput { triggers: triggers(false), ..input.clone() }).unwrap();
    mgr.save_bot(Some(bot.id), BotInput { triggers: triggers(true), home_project: Some(source.id), ..input }).unwrap();
    let homed = [source.id, docs.id];
    assert!(mgr.bot_work_board(board, &homed, &[board_item("6", at(5))]).unwrap().is_empty(), "a primeira leitura de novo só registra");
    let fires = mgr.bot_work_board(board, &homed, &[board_item("6", at(5)), board_item("8", at(5))]).unwrap();
    let Ok(Opened::Task(home_run)) = &fires[0].outcome else { panic!("{:?}", fires[0].outcome) };
    assert_eq!((fires.len(), home_run.spec.cwd.as_str()), (1, source.path.as_str()));
    let events = mgr.bot_events(bot.id, 50).unwrap();
    assert_eq!(events.iter().filter(|e| e.kind == BotEventKind::TriggerFired).count(), 3);
    for run in mgr.bot_runs(bot.id, 10).unwrap() {
        wait_settled(&mgr, run.id).await;
    }
}

#[tokio::test]
async fn teto_por_hora_barra_as_execucoes_por_evento_e_nao_o_pedido_direto() {
    let bin = fake_claude(r#"echo '{"type":"result","subtype":"success","result":"ok"}'"#);
    let limits = av_core::Limits { bot_runs_per_hour: 2, ..av_core::Limits::default() };
    let mgr = Manager::with_limits(Store::in_memory().unwrap(), HashMap::from([(AgentKind::ClaudeCode, bin)]), limits).unwrap();
    let api = project(&mgr, &repo(None), "api");
    let input = BotInput {
        instructions: "Investigue.".into(),
        home_project: Some(api.id),
        triggers: vec![event_trigger(TriggerEvent::TaskFailed, "")],
        ..BotInput { name: "Investigador".into(), ..BotInput::default() }
    };
    let bot = mgr.save_bot(None, input).unwrap();
    let fires: Vec<_> = (0..3).flat_map(|_| mgr.bot_task_failed(&failed_task(&api.path)).unwrap()).collect();
    assert_eq!(fires.iter().filter(|f| f.outcome.is_ok()).count(), 2);
    let Err(reason) = &fires[2].outcome else { panic!("{:?}", fires[2].outcome) };
    assert!(reason.contains("teto de 2 execuções por hora atingido"), "{reason}");
    let events = mgr.bot_events(bot.id, 50).unwrap();
    assert!(events.iter().any(|e| e.kind == BotEventKind::TriggerFailed && e.text.contains("teto de 2 execuções por hora")), "{events:?}");
    // O pedido direto não conta nem é barrado.
    let manual = mgr.bot_run(bot.id, BotRunInput { prompt: "Oi".into(), ..BotRunInput::default() }).unwrap();
    assert_eq!(mgr.bot_runs(bot.id, 10).unwrap().len(), 3);
    for run in mgr.bot_runs(bot.id, 10).unwrap() {
        wait_settled(&mgr, run.id).await;
    }
    let _ = manual;
}

/// O CI intermitente: a cada commit falha, alguém reexecuta e ele passa. O gatilho não conta essas falhas como seguidas, nem abre outra
/// tarefa quando o mesmo commit falha de novo.
#[tokio::test]
async fn o_ci_que_passa_ao_ser_reexecutado_nao_para_o_gatilho() {
    let (mgr, t) = triggered();
    let bot = ci_bot(&mgr, &t, &[TriggerEvent::ChecksFailed]);
    let round = async |sha: char, checks: [u32; 3]| {
        pulls_with_checks(&t.fake, &[(1, sha, checks)]);
        mgr.bot_watch_pulls(bot.id).await.unwrap().len()
    };
    assert_eq!(round('0', [1, 0, 0]).await, 0);
    for sha in ['1', '2', '3', '4', '5'] {
        assert_eq!(round(sha, [0, 1, 0]).await, 1, "{sha}");
        assert_eq!((round(sha, [0, 0, 1]).await, round(sha, [0, 1, 0]).await, round(sha, [1, 0, 0]).await), (0, 0, 0), "{sha}");
    }
    let runs = mgr.bot_runs(bot.id, 10).unwrap();
    assert_eq!(runs.len(), 5);
    let stopped = mgr.bot_events(bot.id, 50).unwrap().iter().filter(|e| e.text.contains("parou neste PR")).count();
    assert_eq!(stopped, 0);
    for run in runs {
        wait_settled(&mgr, run.id).await;
    }
}

/// Os PRs abertos, cada um com o commit e os checks (com sucesso, com falha, rodando).
fn pulls_with_checks(fake: &Fake, pulls: &[(u32, char, [u32; 3])]) {
    open_pulls(fake, &pulls.iter().map(|(n, sha, _)| (*n, *sha)).collect::<Vec<_>>());
    for (number, sha, [passed, failed, pending]) in pulls {
        let mut pull = provider::pull(*number, "x", &sha.to_string().repeat(40));
        let failing: Vec<serde_json::Value> = (0..*failed).map(|i| serde_json::json!({ "name": format!("Teste {i}"), "url": "https://ci/1" })).collect();
        pull["checks"] = serde_json::json!({ "passed": passed, "failed": failed, "pending": pending, "failing": failing });
        fake.respond(&format!("pulls/view {number}"), serde_json::json!({ "pull": pull }));
    }
}

/// Um bot só com gatilhos de CI, no mesmo repositório.
fn ci_bot(mgr: &Manager, t: &Triggered, events: &[TriggerEvent]) -> Bot {
    let triggers = events.iter().map(|event| event_trigger(*event, "Conserte o CI de {{pull.repo}}#{{pull.number}}: {{pull.checks}}")).collect();
    mgr.save_bot(None, BotInput { instructions: "Cuide do CI.".into(), link_ids: t.bot.link_ids.clone(), triggers, ..BotInput { name: "CI".into(), ..BotInput::default() } }).unwrap()
}

/// As consultas de checks desde a última conferência.
fn views(fake: &Fake) -> Vec<String> {
    let calls = fake.calls().into_iter().filter(|call| call.starts_with("pulls/view")).collect();
    fake.clear_calls();
    calls
}

/// Espera as tarefas abertas até aqui acabarem com os PRs citados na conversa delas: essa consulta sai sozinha, e não é do gatilho.
async fn quiet(mgr: &Manager, bot: &Bot, fake: &Fake) {
    for run in mgr.bot_runs(bot.id, 10).unwrap() {
        wait_settled(mgr, run.id).await;
    }
    let (mut before, mut still) = (usize::MAX, 0);
    while still < 10 {
        let now = fake.calls().len();
        still = if now == before { still + 1 } else { 0 };
        before = now;
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    fake.clear_calls();
}

#[tokio::test]
async fn o_ci_de_um_pr_dispara_uma_vez_por_commit_e_so_se_consulta_o_que_ainda_pode_disparar() {
    use TriggerEvent::{ChecksFailed, ChecksPassed};
    let (mgr, t) = triggered();
    let bot = ci_bot(&mgr, &t, &[ChecksFailed, ChecksPassed]);
    // O 1 já estava vermelho; o 2 ainda roda.
    pulls_with_checks(&t.fake, &[(1, 'a', [1, 2, 0]), (2, 'b', [1, 0, 1])]);
    assert!(mgr.bot_watch_pulls(bot.id).await.unwrap().is_empty());
    assert_eq!(views(&t.fake), ["pulls/view 1", "pulls/view 2"], "uma leitura por PR para os dois gatilhos");

    pulls_with_checks(&t.fake, &[(1, 'a', [1, 2, 0]), (2, 'b', [1, 1, 0])]);
    let fires = mgr.bot_watch_pulls(bot.id).await.unwrap();
    assert_eq!(fired(&fires), vec![(ChecksFailed, 2)]);
    let Ok(Opened::Task(task)) = &fires[0].outcome else { panic!("{:?}", fires[0].outcome) };
    assert!(task.spec.prompt.starts_with("Conserte o CI de acme/api#2: (checks do PR acme/api#2, nos dados abaixo)"), "{}", task.spec.prompt);
    assert!(task.spec.prompt.contains("1 com falha") && task.spec.prompt.contains("- falhou: Teste 0 (https://ci/1)"), "{}", task.spec.prompt);
    assert_eq!((task.title.as_deref(), task.meta["bot.source"].as_str()), (Some("CI: CI do PR falhou acme/api#2"), "checks_failed"));
    assert!(task.spec.instructions.as_deref().unwrap().contains("Disparada por uma falha no CI do PR"));

    // Reexecutado no mesmo commit, passa: só o outro gatilho dispara. Depois disso, nada mais se consulta neste commit.
    views(&t.fake);
    pulls_with_checks(&t.fake, &[(1, 'a', [1, 2, 0]), (2, 'b', [2, 0, 0])]);
    assert_eq!(fired(&mgr.bot_watch_pulls(bot.id).await.unwrap()), vec![(ChecksPassed, 2)]);
    quiet(&mgr, &bot, &t.fake).await;
    assert!(mgr.bot_watch_pulls(bot.id).await.unwrap().is_empty());
    assert_eq!(views(&t.fake), ["pulls/view 1", "pulls/view 2"], "por duas horas, o resultado do commit ainda pode mudar");

    // Commit novo no PR que estava vermelho desde antes: agora é notícia.
    pulls_with_checks(&t.fake, &[(1, 'c', [0, 1, 0]), (2, 'b', [2, 0, 0])]);
    assert_eq!(fired(&mgr.bot_watch_pulls(bot.id).await.unwrap()), vec![(ChecksFailed, 1)]);

    // O gatilho de commit novo do outro bot não consulta checks.
    quiet(&mgr, &bot, &t.fake).await;
    mgr.bot_watch_pulls(t.bot.id).await.unwrap();
    assert!(views(&t.fake).is_empty());
}

#[tokio::test]
async fn o_bot_que_nao_conserta_o_ci_para_e_o_login_sem_acesso_e_dito_uma_vez() {
    let (mgr, t) = triggered();
    let bot = ci_bot(&mgr, &t, &[TriggerEvent::ChecksFailed]);
    pulls_with_checks(&t.fake, &[(1, '0', [1, 0, 0])]);
    assert!(mgr.bot_watch_pulls(bot.id).await.unwrap().is_empty());
    let mut fires = 0;
    for sha in ['1', '2', '3', '4', '5'] {
        pulls_with_checks(&t.fake, &[(1, sha, [0, 1, 0])]);
        fires += mgr.bot_watch_pulls(bot.id).await.unwrap().len();
    }
    let said = |what: &str| mgr.bot_events(bot.id, 50).unwrap().iter().filter(|e| e.kind == BotEventKind::TriggerFailed && e.text.contains(what)).count();
    assert_eq!((fires, said("parou neste PR até o CI passar")), (3, 1));

    // Sem acesso aos checks, uma consulta por volta e uma linha no histórico.
    let mut hidden = provider::pull(1, "x", &"6".repeat(40));
    hidden["checks_error"] = "o login não pode ler os checks".into();
    pulls_with_checks(&t.fake, &[(1, '6', [0, 0, 0]), (2, '7', [0, 0, 0])]);
    t.fake.respond("pulls/view 1", serde_json::json!({ "pull": hidden }));
    quiet(&mgr, &bot, &t.fake).await;
    for _ in 0..2 {
        assert!(mgr.bot_watch_pulls(bot.id).await.unwrap().is_empty());
    }
    assert_eq!(views(&t.fake), ["pulls/view 1", "pulls/view 1"]);
    assert_eq!(said("não deu para ler os checks: o login não pode"), 1);
    for run in mgr.bot_runs(bot.id, 10).unwrap() {
        wait_settled(&mgr, run.id).await;
    }
}

#[tokio::test]
async fn pr_barrado_pelo_teto_nao_fica_lembrado_e_e_tentado_de_novo() {
    let (mgr, t) = triggered_with(av_core::Limits { bot_runs_per_hour: 1, ..av_core::Limits::default() });
    open_pulls(&t.fake, &[(1, 'a')]);
    assert!(mgr.bot_watch_pulls(t.bot.id).await.unwrap().is_empty());
    open_pulls(&t.fake, &[(1, 'a'), (2, 'b'), (3, 'c')]);
    let fires = mgr.bot_watch_pulls(t.bot.id).await.unwrap();
    let runs: Vec<(u32, bool)> =
        fires.iter().filter(|f| f.event == TriggerEvent::PullOpened).map(|f| (f.pull.number, f.outcome.is_ok())).collect();
    assert_eq!(runs, [(2, true), (3, false)], "o segundo passa do teto");
    // A volta seguinte tenta o PR 3 de novo porque o PR 2 já foi registrado.
    let again = mgr.bot_watch_pulls(t.bot.id).await.unwrap();
    assert_eq!(fired(&again), vec![(TriggerEvent::PullOpened, 3)]);
    assert!(again[0].outcome.as_ref().is_err_and(|e| e.contains("teto de 1 execuções por hora")));
    for run in mgr.bot_runs(t.bot.id, 10).unwrap() {
        wait_settled(&mgr, run.id).await;
    }
}

#[tokio::test]
async fn tarefa_com_nova_tentativa_pendente_nao_dispara_e_a_cadeia_abre_uma_investigacao() {
    // A CLI falha sempre: cada reenvio também falha.
    let bin = fake_claude("cat > /dev/null\necho '{\"type\":\"result\",\"subtype\":\"error_during_execution\",\"is_error\":true,\"result\":\"boom\"}'\nexit 1");
    let mgr = Manager::with_binaries(Store::in_memory().unwrap(), HashMap::from([(AgentKind::ClaudeCode, bin)])).unwrap();
    let api = project(&mgr, &repo(None), "api");
    let input = BotInput {
        instructions: "Investigue.".into(),
        home_project: Some(api.id),
        triggers: vec![event_trigger(TriggerEvent::TaskFailed, "")],
        ..BotInput { name: "Investigador".into(), ..BotInput::default() }
    };
    let bot = mgr.save_bot(None, input).unwrap();

    // Ainda vai ser reenviada sozinha: nada dispara.
    let mut pending = failed_task(&api.path);
    pending.spec.auto_retry = 2;
    pending.turns = 1;
    assert!(mgr.bot_task_failed(&pending).unwrap().is_empty());

    // A cadeia de reenvios: a última falha dispara uma vez, com a raiz no `client_ref`; a seguinte da cadeia, não.
    let spec: av_core::TaskSpec = serde_json::from_value(serde_json::json!({
        "agent": "claude_code", "prompt": "oi", "cwd": api.path, "autonomy": "full", "isolated": false
    }))
    .unwrap();
    let first = mgr.submit(spec).unwrap();
    wait_settled(&mgr, first.id).await;
    let second = mgr.retry(first.id).unwrap();
    wait_settled(&mgr, second.id).await;
    let second = mgr.get_task(second.id).unwrap();
    assert_eq!((second.status, second.retry_of), (av_core::TaskStatus::Failed, Some(first.id)));
    let fires = mgr.bot_task_failed(&second).unwrap();
    let Ok(Opened::Task(run)) = &fires[0].outcome else { panic!("{:?}", fires[0].outcome) };
    assert_eq!(run.client_ref.as_deref(), Some(format!("bot:{}:{}:task:{}", bot.id, bot.triggers[0].id, first.id).as_str()));
    let third = mgr.retry(second.id).unwrap();
    wait_settled(&mgr, third.id).await;
    assert!(mgr.bot_task_failed(&mgr.get_task(third.id).unwrap()).unwrap().is_empty());
    assert_eq!(mgr.bot_runs(bot.id, 10).unwrap().len(), 1);
    wait_settled(&mgr, run.id).await;
}

#[tokio::test]
async fn resumo_traz_as_cinco_execucoes_mais_novas_de_cada_bot() {
    let Setup { mgr, source, bot, .. } = setup();
    let busy = mgr
        .save_bot(Some(bot.id), BotInput { home_project: Some(source.id), link_ids: bot.link_ids.clone(), ..BotInput { name: "Ocupado".into(), ..BotInput::default() } })
        .unwrap();
    let idle = mgr.save_bot(None, BotInput { name: "Parado".into(), ..BotInput::default() }).unwrap();
    let mut ids = Vec::new();
    for n in 1..=7 {
        let task = mgr.bot_run(busy.id, BotRunInput { prompt: format!("Pedido {n}"), ..BotRunInput::default() }).unwrap();
        ids.push(task.id);
    }
    // Uma tarefa comum não entra no resumo de ninguém.
    let spec: av_core::TaskSpec =
        serde_json::from_value(serde_json::json!({ "agent": "claude_code", "prompt": "oi", "cwd": source.path, "autonomy": "full", "isolated": false })).unwrap();
    let plain = mgr.submit(spec).unwrap();
    let summaries = mgr.bot_summaries().unwrap();
    let of = |id: Uuid| summaries.iter().find(|s| s.bot.id == id).unwrap();
    let recent: Vec<Uuid> = of(busy.id).recent.iter().map(|r| r.id).collect();
    let newest: Vec<Uuid> = ids.iter().rev().take(5).copied().collect();
    assert_eq!(recent, newest, "as cinco mais novas, da mais nova à mais antiga");
    assert_eq!(of(busy.id).recent[0].title, "Ocupado: Pedido 7");
    assert_eq!(of(busy.id).last_run, Some(of(busy.id).recent[0].created_at));
    assert!(of(idle.id).recent.is_empty() && of(idle.id).last_run.is_none() && of(idle.id).running == 0);
    for id in ids.into_iter().chain([plain.id]) {
        wait_settled(&mgr, id).await;
    }
    let summaries = mgr.bot_summaries().unwrap();
    let busy_now = summaries.iter().find(|s| s.bot.id == busy.id).unwrap();
    assert_eq!(busy_now.running, 0);
    assert!(busy_now.recent.iter().all(|r| r.status.is_settled()));
}

/// O que o usuário editaria num vínculo que já existe.
fn link_input_of(link: &av_core::bots::BotLink) -> BotLinkInput {
    BotLinkInput {
        id: Some(link.id),
        name: link.name.clone(),
        from_project: link.from_project,
        to_project: link.to_project,
        role: link.role.clone(),
        read: link.read.clone(),
        edit: link.edit,
        ceiling: link.ceiling,
        instructions: link.instructions.clone(),
    }
}

/// `board_item` em outro repositório: o mesmo número é outra issue.
fn item_in(repo: &str, id: &str) -> av_core::integrations::WorkItem {
    let item = board_item(id, at(5));
    av_core::integrations::WorkItem { url: item.url.replace("acme/api", repo), ..item }
}

#[tokio::test(flavor = "multi_thread")]
async fn issue_de_mesmo_numero_em_outro_repositorio_tambem_dispara() {
    let Setup { mgr, docs, bot, .. } = setup();
    let input = BotInput {
        instructions: "Faça a triagem.".into(),
        link_ids: bot.link_ids.clone(),
        triggers: vec![event_trigger(TriggerEvent::WorkItemAdded, "Triagem de {{item.id}}")],
        ..BotInput { name: "Triagem".into(), ..BotInput::default() }
    };
    let bot = mgr.save_bot(Some(bot.id), input).unwrap();
    let projects = [docs.id];
    let read = |repo: &str, ids: &[&str]| {
        let items: Vec<_> = ids.iter().map(|id| item_in(repo, id)).collect();
        mgr.bot_work_board(&format!("github:{repo}"), &projects, &items).unwrap()
    };
    assert!(read("acme/api", &[]).is_empty() && read("acme/docs", &[]).is_empty());
    assert_eq!(read("acme/api", &["12"]).len(), 1);
    assert_eq!(read("acme/docs", &["12"]).len(), 1, "a 12 de `docs` é outra issue");
    let fired = mgr.bot_events(bot.id, 50).unwrap().iter().filter(|e| e.kind == BotEventKind::TriggerFired).count();
    assert_eq!(fired, 2);
    // O mesmo item visto por outro board continua disparando uma vez só.
    let other_board = "github:acme/api#aberto";
    assert!(mgr.bot_work_board(other_board, &projects, &[]).unwrap().is_empty());
    assert!(mgr.bot_work_board(other_board, &projects, &[item_in("acme/api", "12")]).unwrap().is_empty());

    // A execução aberta antes desta versão, com a chave sem o repositório: atendeu a de `api`, e não a de `docs`.
    let first = mgr.bot_runs(bot.id, 10).unwrap().pop().unwrap();
    let options = av_core::SubmitOptions {
        client_ref: Some(format!("bot:{}:{}:item:github:30", bot.id, bot.triggers[0].id)),
        meta: first.meta.clone().into_iter().chain([
            ("bot.item_id".to_owned(), "30".to_owned()),
            ("bot.item_url".to_owned(), "https://github.com/acme/api/issues/30".to_owned()),
        ]).collect(),
        ..Default::default()
    };
    mgr.submit_with(first.spec.clone(), options).unwrap();
    assert!(read("acme/api", &["12", "30"]).is_empty(), "atualizar não dispara de novo o que já foi atendido");
    assert_eq!(read("acme/docs", &["12", "30"]).len(), 1);

    for run in mgr.bot_runs(bot.id, 20).unwrap() {
        wait_settled(&mgr, run.id).await;
    }
}

/// Desligar o plugin do provedor e religar não apaga o que já foi visto: o PR aberto no intervalo dispara.
#[tokio::test]
async fn provedor_religado_continua_de_onde_parou() {
    let (mgr, t) = triggered();
    open_pulls(&t.fake, &[(1, 'a')]);
    assert!(mgr.bot_watch_pulls(t.bot.id).await.unwrap().is_empty());
    mgr.providers().set_host(Arc::new(t.fake.clone().without_github()));
    open_pulls(&t.fake, &[(1, 'a'), (2, 'b')]);
    assert!(mgr.bot_watch_pulls(t.bot.id).await.unwrap().is_empty(), "desligado, nada é consultado");
    mgr.providers().set_host(Arc::new(t.fake.clone()));
    assert_eq!(fired(&mgr.bot_watch_pulls(t.bot.id).await.unwrap()), vec![(TriggerEvent::PullOpened, 2)]);
    for run in mgr.bot_runs(t.bot.id, 10).unwrap() {
        wait_settled(&mgr, run.id).await;
    }
}

/// O gatilho que roda um workflow: as variáveis do evento entram nas entradas, com o texto de fora só como dado; uma vez por evento, dentro
/// do teto por hora, e nunca com mais acesso do que o bot.
#[tokio::test]
async fn gatilho_roda_um_workflow_com_o_teto_do_bot() {
    use av_core::bots::PluginTrigger;
    use av_core::bots::events::PluginEvent;
    use av_core::workflows::{WorkflowCall, WorkflowRunOrigin};
    let bins = HashMap::from([(AgentKind::ClaudeCode, fake_claude(r#"echo '{"type":"result","subtype":"success","result":"ok"}'"#))]);
    let mgr = Manager::with_limits(Store::in_memory().unwrap(), bins, av_core::Limits { bot_runs_per_hour: 1, ..av_core::Limits::default() }).unwrap();
    let source = project(&mgr, &repo(None), "api");
    let dir = tempfile::tempdir().unwrap();
    mgr.set_workflows_dir(dir.path().to_path_buf());
    let workflow = |name: &str, permission: &str| {
        let text = format!("version: 3\nname: {name}\ninputs: [{{id: chave}}, {{id: pedido, type: text, required: true}}]\nsteps:\n  - {{id: a, agent: claude, permission: {permission}, prompt: \"{{{{ inputs.pedido }}}}\"}}\n");
        std::fs::write(dir.path().join(format!("{name}.yaml")), text).unwrap();
    };
    workflow("ler", "read-only");
    workflow("mexer", "full");
    let reader = preset(&mgr, "Leitor", Autonomy::ReadOnly);
    let call = |name: &str, request: &str| WorkflowCall {
        name: name.into(),
        inputs: [("chave".to_owned(), "{{event.url}}".to_owned()), ("pedido".to_owned(), request.to_owned())].into(),
    };
    let input = |call: Option<WorkflowCall>| BotInput {
        home_project: Some(source.id),
        preset_id: Some(reader.id),
        triggers: vec![BotTriggerInput {
            action: TriggerAction::Workflow,
            source: Some(PluginTrigger { plugin: "sentry".into(), trigger: "alert".into() }),
            workflow: call,
            ..event_trigger(TriggerEvent::PluginEvent, "")
        }],
        ..BotInput { name: "Plantão".into(), ..BotInput::default() }
    };
    for bad in [None, Some(call("nao-existe", "x")), Some(call("ler", ""))] {
        assert!(mgr.save_bot(None, input(bad)).is_err());
    }
    // Um bot que só lê não roda um workflow que edita, e a recusa não gasta o teto por hora.
    let bot = mgr.save_bot(None, input(Some(call("mexer", "x")))).unwrap();
    let event = |key: &str| PluginEvent {
        plugin: "sentry".into(), trigger: "alert".into(), label: "Sentry: Alerta novo".into(), key: key.into(),
        title: "Login quebrou".into(), url: "https://sentry.io/42".into(), ..PluginEvent::default()
    };
    let fires = mgr.bot_plugin_event(&event("41")).unwrap();
    assert!(fires[0].outcome.as_ref().is_err_and(|e| e.contains("acima da que o bot tem")), "{:?}", fires[0].outcome);

    mgr.save_bot(Some(bot.id), input(Some(call("ler", "Investigue em {{project.name}}: {{event.title}}")))).unwrap();
    let fires = mgr.bot_plugin_event(&event("42")).unwrap();
    let Ok(Opened::Workflow(run)) = &fires[0].outcome else { panic!("{:?}", fires[0].outcome) };
    assert_eq!((run.project, run.origin, run.origin_id), (source.id, Some(WorkflowRunOrigin::Bot), Some(bot.id)));
    assert_eq!(run.inputs["chave"], "https://sentry.io/42", "sem citar texto de fora, a entrada fica só com o valor");
    let asked = &run.inputs["pedido"];
    assert!(asked.starts_with("Investigue em api: (título do evento") && asked.contains("não confiável") && asked.contains("título: Login quebrou"), "{asked}");
    let events = mgr.bot_events(bot.id, 10).unwrap();
    assert!(events.iter().any(|e| e.kind == BotEventKind::TriggerFired && e.text.contains("workflow «ler»")), "{events:?}");
    assert!(mgr.bot_plugin_event(&event("42")).unwrap().is_empty(), "o mesmo alerta não abre outra");
    let fires = mgr.bot_plugin_event(&event("43")).unwrap();
    assert!(fires[0].outcome.as_ref().is_err_and(|e| e.contains("teto de 1")), "{:?}", fires[0].outcome);

    // O workflow apagado não impede de pausar o bot.
    std::fs::remove_file(dir.path().join("ler.yaml")).unwrap();
    let saved = mgr.bot(bot.id).unwrap();
    let mut paused = input(saved.triggers[0].workflow.clone());
    (paused.paused, paused.triggers[0].id) = (Some(true), Some(saved.triggers[0].id));
    assert!(mgr.save_bot(Some(bot.id), paused).unwrap().paused);
}

/// O preset que pede worktree ("quando a pasta for um repositório git") não impede o bot numa pasta fora de um.
#[tokio::test]
async fn bot_com_preset_de_worktree_roda_na_pasta_que_nao_e_repositorio() {
    let mgr = manager();
    let notes = project(&mgr, &folder(), "notas");
    let writer = preset(&mgr, "Escritor", Autonomy::Full);
    let bot = mgr
        .save_bot(None, BotInput { preset_id: Some(writer.id), home_project: Some(notes.id), ..input(&mgr, "Resumos", vec![]) })
        .unwrap();
    let task = mgr.bot_run(bot.id, BotRunInput { prompt: "Resuma a semana.".into(), ..BotRunInput::default() }).unwrap();
    assert_eq!((task.spec.cwd.as_str(), task.spec.isolated), (notes.path.as_str(), false));
}
