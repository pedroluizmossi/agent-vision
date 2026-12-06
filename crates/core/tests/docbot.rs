//! Bot de documentação no `Manager`: cadastro, pedidos, análises, lacunas e o preparo da edição no destino.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use av_core::docbot::events::{FireOutcome, PullFire};
use av_core::docbot::{
    Analysis, AnalysisStatus, Bot, BotEventKind, BotInput, BotKind, BotLinkInput, BotRunInput, BotTriggerInput,
    DocRequest, Fact, Gap, GapState, LinkEdit, PublishWhen, PullRef, Report, RequestState, RunSource, TriggerAction,
    TriggerEvent, Verdict,
};
use av_core::work::WorkStatus;
use av_core::{AgentKind, Autonomy, Manager, ManagerError, PresetInput, Project, Store};
use chrono::Utc;
use uuid::Uuid;

fn fake_claude(body: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("av-test-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    av_fake_cli::sh(&dir.join("claude"), body)
}

fn manager() -> Manager {
    let bin = fake_claude(r#"echo '{"type":"result","subtype":"success","result":"ok"}'"#);
    Manager::with_binaries(Store::in_memory().unwrap(), HashMap::from([(AgentKind::ClaudeCode, bin)])).unwrap()
}

/// Uma pasta nova e canônica no temporário.
fn folder() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("av-docbot-{}", Uuid::new_v4()));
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
        surface: vec!["src/auth/**".into()],
        edit: LinkEdit::Propose,
        ceiling: Autonomy::Edit,
        publish: PublishWhen::OnSourceRelease,
        instructions: String::new(),
    }
}

/// O bot com estes vínculos: cada um é gravado no cadastro (com `id`, altera o que existe; sem, cria).
fn input(mgr: &Manager, name: &str, links: Vec<BotLinkInput>) -> BotInput {
    let link_ids = links.into_iter().map(|link| mgr.save_link(link.id, link).unwrap().id).collect();
    BotInput { name: name.into(), link_ids, ..BotInput::default() }
}

fn pull(number: u32) -> PullRef {
    PullRef { owner: "acme".into(), repo: "api".into(), number }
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

/// Uma lacuna nova (versão 0) do pedido, no primeiro vínculo do bot.
fn gap(bot: &Bot, request: &DocRequest, analysis: &Analysis, path: &str, state: GapState) -> Gap {
    let link = bot.links[0].clone();
    Gap {
        id: Uuid::new_v4(),
        request_id: request.id,
        bot_id: bot.id,
        target_project: link.to_project,
        link,
        path: path.into(),
        start_line: 1,
        end_line: 1,
        quote: "O access token é válido por 24 horas.".into(),
        subject: "Validade do access token".into(),
        fingerprint: format!("fp-{path}"),
        why: "Contradiz o novo TTL de 1 h.".into(),
        proposal: "O access token é válido por 1 hora.".into(),
        derived: false,
        state,
        first_analysis: analysis.id,
        last_analysis: analysis.id,
        last_sha: analysis.head_sha.clone(),
        target_sha: "a17e0c4a17e0c4".into(),
        work_item_id: None,
        task_id: None,
        after_gap: None,
        published: None,
        files: Vec::new(),
        prepared: 0,
        note: None,
        feedback: None,
        created_at: Utc::now(),
        updated_at: Utc::now(),
        version: 0,
    }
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
    let with_preset = BotInput { editor_preset_id: Some(missing), ..input(&mgr, "Outro", vec![]) };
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
    // O vínculo confere projetos, padrões e teto.
    assert!(matches!(mgr.save_link(None, link(source.id, missing)), Err(ManagerError::ProjectNotFound(_))));
    let bad_glob = BotLinkInput { read: vec!["../fora/**".into()], ..link(source.id, docs.id) };
    assert!(is_invalid(mgr.save_link(None, bad_glob)));
    let full = BotLinkInput { ceiling: Autonomy::Full, ..link(source.id, docs.id) };
    assert!(is_invalid(mgr.save_link(None, full)));
    let many = BotLinkInput { read: (0..33).map(|i| format!("docs{i}/**")).collect(), ..link(source.id, docs.id) };
    assert!(is_invalid(mgr.save_link(None, many)));
    assert!(is_invalid(mgr.save_link(None, BotLinkInput { name: "x".repeat(61), ..link(source.id, docs.id) })));
    assert!(matches!(mgr.save_link(Some(missing), link(source.id, docs.id)), Err(ManagerError::DocbotNotFound(_))));

    // Editar o vínculo vale para o bot; editar o bot mantém id e criação.
    let kept = BotLinkInput { id: Some(bot.links[0].id), role: "sdk".into(), name: "Portal".into(), ..link(source.id, docs.id) };
    let edited = mgr.save_bot(Some(bot.id), BotInput { paused: Some(true), ..input(&mgr, "Docs", vec![kept]) }).unwrap();
    assert_eq!((edited.id, edited.links[0].id, edited.links[0].role.as_str(), edited.paused), (bot.id, bot.links[0].id, "sdk", true));
    assert_eq!((edited.links[0].name.as_str(), edited.created_at), ("Portal", bot.created_at));
    assert_eq!(edited.triggers, Vec::new(), "bot novo começa sem gatilhos");

    // Apagar leva os pedidos junto; o vínculo fica (é cadastro próprio).
    let resumed = BotInput { paused: Some(false), ..input(&mgr, "Docs", vec![BotLinkInput { id: Some(bot.links[0].id), ..link(source.id, docs.id) }]) };
    assert!(!mgr.save_bot(Some(bot.id), resumed).unwrap().paused);
    let request = mgr.docbot_open_request(bot.id, pull(1), "PR").unwrap();
    mgr.delete_bot(bot.id).unwrap();
    assert!(matches!(mgr.bot(bot.id), Err(ManagerError::DocbotNotFound(_))));
    assert!(matches!(mgr.docbot_request(request.id), Err(ManagerError::DocbotNotFound(_))));
    assert!(matches!(mgr.delete_bot(bot.id), Err(ManagerError::DocbotNotFound(_))));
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
    assert!(matches!(mgr.link(second.id), Err(ManagerError::DocbotNotFound(_))));
    assert!(matches!(mgr.delete_link(second.id), Err(ManagerError::DocbotNotFound(_))));
}

#[test]
fn pedido_e_idempotente_pelo_pr_e_exige_vinculo_a_partir_da_origem() {
    let Setup { mgr, source, docs, bot } = setup();
    assert_eq!(mgr.docbot_source_project(&pull(42)).unwrap(), source.id, "remote comparado sem caixa");
    let other = PullRef { repo: "outro".into(), ..pull(42) };
    assert!(is_invalid(mgr.docbot_source_project(&other)));

    let first = mgr.docbot_open_request(bot.id, pull(42), "Token de 1 h").unwrap();
    assert_eq!((first.source_project, first.state, first.version), (source.id, RequestState::Open, 1));
    let again = mgr.docbot_open_request(bot.id, PullRef { owner: "ACME".into(), ..pull(42) }, "outro título").unwrap();
    assert_eq!(again, first, "o mesmo PR devolve o mesmo pedido");
    let second = mgr.docbot_open_request(bot.id, pull(43), "Outro").unwrap();
    assert_ne!(second.id, first.id);
    let ids: Vec<Uuid> = mgr.docbot_requests(bot.id).unwrap().iter().map(|r| r.id).collect();
    assert_eq!(ids, vec![second.id, first.id], "mais recentes primeiro");
    let events = mgr.docbot_events(bot.id, Some(first.id), 10).unwrap();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].kind, BotEventKind::RequestOpened);

    // Sem vínculo a partir da origem, e com o bot pausado.
    let reverse = mgr.save_bot(None, input(&mgr, "Reverso", vec![link(docs.id, source.id)])).unwrap();
    assert!(is_invalid(mgr.docbot_open_request(reverse.id, pull(42), "PR")));
    let paused = mgr.save_bot(None, BotInput { paused: Some(true), ..input(&mgr, "Pausado", vec![link(source.id, docs.id)]) }).unwrap();
    assert!(is_invalid(mgr.docbot_open_request(paused.id, pull(42), "PR")));
}

#[test]
fn analise_e_idempotente_pelo_commit_e_refazer_cria_outra_geracao() {
    let Setup { mgr, bot, .. } = setup();
    let request = mgr.docbot_open_request(bot.id, pull(42), "PR").unwrap();
    let sha = "9f3c2a19f3c2a19f3c2a1";
    let (first, created) = mgr.docbot_begin_analysis(request.id, sha, Some("51be7d0"), false).unwrap();
    assert!(created);
    assert_eq!((first.status, first.generation), (AnalysisStatus::Running, 0));
    let (same, created) = mgr.docbot_begin_analysis(request.id, &sha.to_uppercase(), None, false).unwrap();
    assert!(!created);
    assert_eq!(same.id, first.id);
    assert!(is_invalid(mgr.docbot_begin_analysis(request.id, "não-é-sha", None, false)));

    // Concluída: sem `force` continua a mesma; com `force`, outra geração.
    mgr.docbot_save_analysis(&Analysis { status: AnalysisStatus::Done, ..first.clone() }).unwrap();
    assert_eq!(mgr.docbot_begin_analysis(request.id, sha, None, false).unwrap().0.id, first.id);
    let (forced, created) = mgr.docbot_begin_analysis(request.id, sha, None, true).unwrap();
    assert!(created);
    assert_eq!(forced.generation, 1);
    // Falhou: a próxima chamada abre outra.
    mgr.docbot_save_analysis(&Analysis { status: AnalysisStatus::Failed, ..forced.clone() }).unwrap();
    let (retry, created) = mgr.docbot_begin_analysis(request.id, sha, None, false).unwrap();
    assert!(created);
    assert_eq!(retry.generation, 2);
    // O commit e a geração de uma análise não mudam.
    assert!(is_invalid(mgr.docbot_save_analysis(&Analysis { generation: 9, ..retry.clone() })));

    // Superar marca só as concluídas.
    let (newer, _) = mgr.docbot_begin_analysis(request.id, "c41d9e0c41d9e0", None, false).unwrap();
    mgr.docbot_supersede(request.id, newer.id).unwrap();
    assert_eq!(mgr.docbot_analysis(first.id).unwrap().superseded_by, Some(newer.id));
    assert_eq!(mgr.docbot_analysis(forced.id).unwrap().superseded_by, None, "a que falhou não é superada");

    // Na subida, as que rodavam ficam interrompidas.
    assert_eq!(mgr.docbot_interrupt_running().unwrap(), 2);
    let detail = mgr.docbot_request(request.id).unwrap();
    assert_eq!(detail.analyses.len(), 4);
    assert_eq!(detail.analyses[0].id, newer.id, "a mais nova primeiro");
    assert_eq!(detail.analyses[0].status, AnalysisStatus::Interrupted);
    assert_eq!(mgr.docbot_interrupt_running().unwrap(), 0);
}

#[test]
fn pedido_e_lacunas_gravam_com_controle_de_versao() {
    let Setup { mgr, bot, .. } = setup();
    let request = mgr.docbot_open_request(bot.id, pull(42), "PR").unwrap();
    let saved = mgr.docbot_save_request(&DocRequest { head_sha: Some("9f3c2a1".into()), ..request.clone() }).unwrap();
    assert_eq!(saved.version, request.version + 1);
    assert!(matches!(mgr.docbot_save_request(&request), Err(ManagerError::Conflict(_))), "versão antiga");

    let (analysis, _) = mgr.docbot_begin_analysis(request.id, "9f3c2a1", None, false).unwrap();
    let a = gap(&bot, &request, &analysis, "content/auth/tokens.md", GapState::Open);
    let b = gap(&bot, &request, &analysis, "content/auth/refresh.md", GapState::Open);
    mgr.docbot_save_gaps(&[a.clone(), b.clone()]).unwrap();
    let stored = mgr.docbot_gaps(request.id).unwrap();
    assert_eq!(stored.iter().map(|g| (g.id, g.version)).collect::<Vec<_>>(), vec![(a.id, 1), (b.id, 1)]);

    // Uma versão velha desfaz a transação inteira.
    let fresh = Gap { why: "novo".into(), ..stored[1].clone() };
    let stale = Gap { why: "velho".into(), ..a.clone() };
    assert!(matches!(mgr.docbot_save_gaps(&[fresh, stale]), Err(ManagerError::Conflict(_))));
    assert_eq!(mgr.docbot_gaps(request.id).unwrap(), stored);

    let ignored = mgr.docbot_ignore_gap(a.id, "já corrigido em outro PR").unwrap();
    assert_eq!((ignored.state, ignored.version, ignored.note.as_deref()), (GapState::Ignored, 2, Some("já corrigido em outro PR")));
    assert!(matches!(mgr.docbot_ignore_gap(a.id, "de novo"), Err(ManagerError::Conflict(_))));
    assert!(is_invalid(mgr.docbot_ignore_gap(b.id, " ")));
    let rated = mgr.docbot_gap_feedback(b.id, false).unwrap();
    assert_eq!((rated.feedback, rated.state), (Some(false), GapState::Open));
    assert_eq!(mgr.docbot_bot_gaps(bot.id, true).unwrap().iter().map(|g| g.id).collect::<Vec<_>>(), vec![b.id]);
    assert_eq!(mgr.docbot_bot_gaps(bot.id, false).unwrap().len(), 2);
}

#[test]
fn pendencias_vem_em_producao_depois_mesclado_depois_aberto() {
    let Setup { mgr, bot, .. } = setup();
    let open = mgr.docbot_open_request(bot.id, pull(1), "aberto").unwrap();
    let merged = mgr.docbot_open_request(bot.id, pull(2), "mesclado").unwrap();
    let released = mgr.docbot_open_request(bot.id, pull(3), "em produção").unwrap();
    let quiet = mgr.docbot_open_request(bot.id, pull(4), "sem pendência").unwrap();
    mgr.docbot_save_request(&DocRequest { state: RequestState::Merged, merge_sha: Some("abcdef1".into()), ..merged.clone() }).unwrap();
    let marked = mgr.docbot_mark_released(released.id).unwrap();
    assert_eq!((marked.state, marked.release_tag.as_deref()), (RequestState::Released, Some("manual")));
    for request in [&open, &merged, &released, &quiet] {
        let (analysis, _) = mgr.docbot_begin_analysis(request.id, "9f3c2a1", None, false).unwrap();
        let state = if request.id == quiet.id { GapState::Done } else { GapState::Open };
        mgr.docbot_save_gaps(&[gap(&bot, request, &analysis, "content/a.md", state)]).unwrap();
    }
    let order: Vec<Uuid> = mgr.docbot_pending(bot.id).unwrap().iter().map(|p| p.request.id).collect();
    assert_eq!(order, vec![released.id, merged.id, open.id]);

    let closed = mgr.docbot_save_request(&DocRequest { state: RequestState::ClosedUnmerged, ..mgr.docbot_request(open.id).unwrap().request }).unwrap();
    assert!(matches!(mgr.docbot_mark_released(closed.id), Err(ManagerError::Conflict(_))));
}

#[test]
fn vinculo_removido_deixa_as_lacunas_pendentes_orfas() {
    let Setup { mgr, source, docs, bot } = setup();
    let request = mgr.docbot_open_request(bot.id, pull(42), "PR").unwrap();
    let (analysis, _) = mgr.docbot_begin_analysis(request.id, "9f3c2a1", None, false).unwrap();
    let open = gap(&bot, &request, &analysis, "content/a.md", GapState::Open);
    let done = gap(&bot, &request, &analysis, "content/b.md", GapState::Done);
    mgr.docbot_save_gaps(&[open.clone(), done.clone()]).unwrap();
    // Outro vínculo (id novo) para o mesmo par origem -> destino: a lacuna continua valendo.
    mgr.save_bot(Some(bot.id), input(&mgr, "Documentação", vec![link(source.id, docs.id)])).unwrap();
    assert_eq!(mgr.docbot_gaps(request.id).unwrap()[0].state, GapState::Open);
    // Sem vínculo para o destino: órfã.
    mgr.save_bot(Some(bot.id), input(&mgr, "Documentação", vec![link(source.id, source.id)])).unwrap();
    let gaps = mgr.docbot_gaps(request.id).unwrap();
    assert_eq!(gaps[0].state, GapState::Orphaned);
    assert!(gaps[0].note.is_some());
    assert_eq!(gaps[1].state, GapState::Done, "lacuna que não está pendente fica");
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
async fn preparar_lacuna_cria_item_e_tarefa_no_destino_com_as_instrucoes_dele() {
    let Setup { mgr, source, docs, bot } = setup();
    mgr.update_project(docs.id, None, Some("Use o glossário do portal.".into()), None).unwrap();
    let editor = preset(&mgr, "Editor de docs", Autonomy::Full);
    let kept = BotLinkInput { id: Some(bot.links[0].id), instructions: "Mantenha o tom do portal.".into(), ..link(source.id, docs.id) };
    let bot = mgr.save_bot(Some(bot.id), BotInput { editor_preset_id: Some(editor.id), ..input(&mgr, "Documentação", vec![kept]) }).unwrap();
    let request = mgr.docbot_open_request(bot.id, pull(42), "Token de 1 h").unwrap();
    let (analysis, _) = mgr.docbot_begin_analysis(request.id, "9f3c2a1", None, false).unwrap();
    let report = Report {
        verdict: Verdict::NeedsUpdate,
        summary: String::new(),
        facts: vec![Fact { subject: "validade do access token".into(), before: Some("24 h".into()), after: Some("1 h".into()), evidence: vec![] }],
        gaps: vec![],
        covered: vec![],
        no_impact_reason: None,
        missing: vec![],
    };
    mgr.docbot_save_analysis(&Analysis { status: AnalysisStatus::Done, report: Some(report), ..analysis.clone() }).unwrap();
    let open = gap(&bot, &request, &analysis, "README.md", GapState::Open);
    mgr.docbot_save_gaps(std::slice::from_ref(&open)).unwrap();

    let prepared = mgr.docbot_prepare_gap(open.id).unwrap();
    assert_eq!(prepared.state, GapState::Preparing);
    assert_eq!(prepared.note, None);
    let item = mgr.work_item(docs.id, prepared.work_item_id.expect("item criado")).unwrap();
    assert_eq!(item.fields.title, "Docs: Validade do access token (acme/api#42)");
    assert_eq!(item.fields.criteria, vec!["A passagem em `README.md` diz: 1 h".to_owned()]);
    assert!(item.fields.description.contains("Mantenha o tom do portal."));
    assert!(item.fields.review_required);
    assert_eq!(item.status, WorkStatus::InProgress);

    let task = mgr.get_task(prepared.task_id.expect("tarefa criada")).unwrap();
    assert_eq!(item.execution_id, Some(task.id));
    assert_eq!(task.spec.cwd, docs.path, "a tarefa nasce no projeto de destino");
    assert!(task.worktree.is_some(), "isolada numa worktree do destino");
    assert_eq!(task.spec.autonomy, Autonomy::Edit, "o teto do vínculo baixa o `full` do preset");
    assert_eq!(task.spec.preset_id, Some(editor.id));
    let instructions = task.spec.instructions.clone().unwrap_or_default();
    assert!(instructions.contains("Escreva em português claro."), "instruções do preset");
    assert!(instructions.contains("Instruções do projeto docs:\nUse o glossário do portal."), "instruções do destino");
    // O PR de origem é de outro repositório: referência, nunca `source` (que comentaria no destino).
    assert_eq!(task.spec.source, None);
    let pr_ref = task.spec.related.first().cloned().expect("o PR como referência");
    assert_eq!((pr_ref.provider.as_str(), pr_ref.id.as_str(), pr_ref.url.as_str()),
        ("github", "42", "https://github.com/acme/api/pull/42"));
    assert_eq!(task.meta.get("bot.id"), Some(&bot.id.to_string()));
    assert_eq!(task.meta.get("bot.gap"), Some(&open.id.to_string()));
    assert_eq!(task.meta.get("bot.pull").map(String::as_str), Some("https://github.com/acme/api/pull/42"));
    assert_eq!(task.client_ref, Some(format!("bot-gap:{}", open.id)), "sem a versão: repetir o preparo acha a mesma tarefa");
    assert_eq!(prepared.prepared, 1);

    // Já em preparo: um segundo clique não cria outro item.
    assert!(matches!(mgr.docbot_prepare_gap(open.id), Err(ManagerError::Conflict(_))));
    let kinds: Vec<BotEventKind> = mgr.docbot_events(bot.id, Some(request.id), 50).unwrap().iter().map(|e| e.kind).collect();
    assert_eq!(kinds.first(), Some(&BotEventKind::EditPrepared));

    // A lacuna seguinte no mesmo arquivo só ganha o item, que depende do anterior.
    let next = Gap { after_gap: Some(open.id), ..gap(&bot, &request, &analysis, "README.md", GapState::Open) };
    mgr.docbot_save_gaps(std::slice::from_ref(&next)).unwrap();
    let waiting = mgr.docbot_prepare_gap(next.id).unwrap();
    assert_eq!(waiting.state, GapState::Preparing);
    assert_eq!(waiting.task_id, None);
    let dependent = mgr.work_item(docs.id, waiting.work_item_id.unwrap()).unwrap();
    assert_eq!(dependent.fields.dependencies, vec![item.id]);

    wait_settled(&mgr, task.id).await;
}

#[test]
fn preparar_lacuna_recusa_vinculo_sem_edicao_e_teto_so_leitura() {
    let Setup { mgr, source, docs, bot } = setup();
    let off = BotLinkInput { id: Some(bot.links[0].id), edit: LinkEdit::Off, ..link(source.id, docs.id) };
    let bot = mgr.save_bot(Some(bot.id), input(&mgr, "Documentação", vec![off])).unwrap();
    let request = mgr.docbot_open_request(bot.id, pull(42), "PR").unwrap();
    let (analysis, _) = mgr.docbot_begin_analysis(request.id, "9f3c2a1", None, false).unwrap();
    let blocked = gap(&bot, &request, &analysis, "README.md", GapState::Open);
    mgr.docbot_save_gaps(std::slice::from_ref(&blocked)).unwrap();
    assert!(is_invalid(mgr.docbot_prepare_gap(blocked.id)));

    // Teto do projeto de destino só leitura: nada é criado (com a edição de volta no vínculo).
    let propose = BotLinkInput { id: Some(bot.links[0].id), ..link(source.id, docs.id) };
    let bot = mgr.save_bot(Some(bot.id), input(&mgr, "Documentação", vec![propose])).unwrap();
    let read_only = gap(&bot, &request, &analysis, "README.md", GapState::Open);
    mgr.docbot_save_gaps(std::slice::from_ref(&read_only)).unwrap();
    mgr.set_terminal_delegation(docs.id, Some(Autonomy::ReadOnly)).unwrap();
    assert!(is_invalid(mgr.docbot_prepare_gap(read_only.id)));
    assert!(mgr.work_items(docs.id).unwrap().is_empty());
    let ignored = gap(&bot, &request, &analysis, "README.md", GapState::Ignored);
    mgr.docbot_save_gaps(std::slice::from_ref(&ignored)).unwrap();
    assert!(matches!(mgr.docbot_prepare_gap(ignored.id), Err(ManagerError::Conflict(_))));
}

// ---------------------------------------------------------------------------------------------------------
// Análise de ponta a ponta, acompanhamento do PR e publicação (gh e analista falsos)

/// `gh` falso: responde pelo arquivo `r/<chave dos argumentos>` (ou `r/<chave>.err`, falhando com o texto) e grava
/// cada chamada em `calls.log` e o stdin (`--input -`, `--body-file -`) em `stdin.log`.
struct FakeGh {
    dir: PathBuf,
    program: PathBuf,
}

/// A chave de uma chamada: os argumentos juntos por espaço, com o que não é letra ou número trocado por `_`.
fn gh_key(args: &str) -> String {
    args.bytes().map(|b| if b.is_ascii_alphanumeric() { b as char } else { '_' }).take(200).collect()
}

impl FakeGh {
    fn new() -> Self {
        let dir = folder();
        std::fs::create_dir_all(dir.join("r")).unwrap();
        let root = av_fake_cli::sh_path(&dir);
        let program = av_fake_cli::sh(&dir.join("gh"), &format!(
            r#"dir='{root}'
printf '%s\n' "$*" >> "$dir/calls.log"
case "$*" in *"--input -"*|*"--body-file -"*) cat >> "$dir/stdin.log"; printf '\n' >> "$dir/stdin.log";; esac
key=$(printf '%s' "$*" | tr -c 'A-Za-z0-9' '_' | cut -c1-200)
if [ -f "$dir/r/$key" ]; then cat "$dir/r/$key"; exit 0; fi
if [ -f "$dir/r/$key.err" ]; then cat "$dir/r/$key.err" >&2; exit 1; fi
echo "gh falso: sem resposta para $*" >&2
exit 1"#
        ));
        Self { dir, program }
    }

    fn respond(&self, args: &str, body: &str) {
        let key = gh_key(args);
        let _ = std::fs::remove_file(self.dir.join("r").join(format!("{key}.err")));
        std::fs::write(self.dir.join("r").join(key), body).unwrap();
    }

    fn calls(&self) -> Vec<String> {
        std::fs::read_to_string(self.dir.join("calls.log")).unwrap_or_default().lines().map(str::to_owned).collect()
    }

    /// A chamada falha com `text` no stderr.
    fn fail(&self, args: &str, text: &str) {
        let key = gh_key(args);
        let _ = std::fs::remove_file(self.dir.join("r").join(&key));
        std::fs::write(self.dir.join("r").join(format!("{key}.err")), text).unwrap();
    }

    fn stdin(&self) -> String {
        std::fs::read_to_string(self.dir.join("stdin.log")).unwrap_or_default()
    }
}

/// A árvore de `files` (caminhos com `/`) gravada no repositório.
fn write_tree(repo: &git2::Repository, files: &[(&str, &str)]) -> git2::Oid {
    let mut builder = repo.treebuilder(None).unwrap();
    let mut dirs: std::collections::BTreeMap<&str, Vec<(&str, &str)>> = Default::default();
    for (path, content) in files {
        match path.split_once('/') {
            Some((dir, rest)) => dirs.entry(dir).or_default().push((rest, content)),
            None => {
                builder.insert(path, repo.blob(content.as_bytes()).unwrap(), 0o100644).unwrap();
            }
        }
    }
    for (dir, files) in dirs {
        builder.insert(dir, write_tree(repo, &files), 0o040000).unwrap();
    }
    builder.write().unwrap()
}

/// Um commit com `files` em `reference`, filho de `parent`.
fn commit_files(dir: &Path, reference: &str, files: &[(&str, &str)], parent: Option<&str>) -> String {
    let repo = git2::Repository::open(dir).unwrap();
    let tree = repo.find_tree(write_tree(&repo, files)).unwrap();
    let sig = git2::Signature::now("Teste", "teste@example.com").unwrap();
    let parents: Vec<git2::Commit> = parent.map(|p| repo.find_commit(git2::Oid::from_str(p).unwrap()).unwrap()).into_iter().collect();
    let parents: Vec<&git2::Commit> = parents.iter().collect();
    repo.commit(Some(reference), &sig, &sig, "commit", &tree, &parents).unwrap().to_string()
}

/// Repositório com `files` na `main` (com a pasta igual) e o remote do GitHub.
fn product_repo(remote: &str, files: &[(&str, &str)]) -> (PathBuf, String) {
    let dir = folder();
    let repo = git2::Repository::init(&dir).unwrap();
    repo.config().unwrap().set_bool("core.autocrlf", false).unwrap();
    repo.set_head("refs/heads/main").unwrap();
    let sha = commit_files(&dir, "HEAD", files, None);
    repo.checkout_head(Some(git2::build::CheckoutBuilder::new().force())).unwrap();
    repo.remote("origin", remote).unwrap();
    (dir, sha)
}

/// O que o teste confere para "nada foi escrito": HEAD, refs, worktrees e o status da pasta.
fn repo_state(dir: &Path) -> String {
    let repo = git2::Repository::open(dir).unwrap();
    let mut out = format!("HEAD={:?}\n", repo.head().ok().and_then(|h| h.target()));
    let mut refs: Vec<String> =
        repo.references().unwrap().flatten().map(|r| format!("{} {:?}", r.name().unwrap_or("?"), r.target())).collect();
    refs.sort();
    out.push_str(&refs.join("\n"));
    out.push_str(&format!("\nworktrees={:?}\n", repo.worktrees().unwrap().iter().map(|w| format!("{w:?}")).collect::<Vec<_>>()));
    let mut options = git2::StatusOptions::new();
    options.include_untracked(true);
    for status in repo.statuses(Some(&mut options)).unwrap().iter() {
        out.push_str(&format!("{:?} {:?}\n", status.path(), status.status()));
    }
    out
}

const TOKEN_OLD: &str = "use std::time::Duration;\n\n/// Validade do access token.\npub const ACCESS_TOKEN_TTL: Duration = Duration::from_secs(86400);\n";
const TOKEN_NEW: &str = "use std::time::Duration;\n\n/// Validade do access token.\npub const ACCESS_TOKEN_TTL: Duration = Duration::from_secs(3600);\n";
const TOKEN_NEWER: &str = "use std::time::Duration;\n\n/// Validade do access token (1 h).\npub const ACCESS_TOKEN_TTL: Duration = Duration::from_secs(3600);\n";
const TTL_LINE: &str = "pub const ACCESS_TOKEN_TTL: Duration = Duration::from_secs(3600);";
const DOCS_TOKENS: &str = "# Tokens\n\nO access token é válido por 24 horas.\n\nUse o refresh token para renovar.\n";
const SDK_REFRESH: &str = "import { client } from \"../src\";\n\n// renove o token a cada 12 horas\nsetInterval(() => client.refresh(), 12 * 60 * 60 * 1000);\n";
const PR_DIFF: &str = "diff --git a/src/auth/token.rs b/src/auth/token.rs\nindex 1111111..2222222 100644\n--- a/src/auth/token.rs\n+++ b/src/auth/token.rs\n@@ -1,4 +1,4 @@\n use std::time::Duration;\n \n /// Validade do access token.\n-pub const ACCESS_TOKEN_TTL: Duration = Duration::from_secs(86400);\n+pub const ACCESS_TOKEN_TTL: Duration = Duration::from_secs(3600);\n";
const VIEW_ARGS: &str = "pr view 42 --repo acme/api --json number,url,title,body,state,headRefOid,baseRefOid,baseRefName,headRefName,mergeCommit,files";

/// `acme/api` (com o PR #42 que muda o TTL), `acme/docs` e `acme/sdk`, um bot com os três vínculos (o próprio
/// README da api também) e o `gh` falso respondendo o PR aberto.
struct World {
    mgr: Manager,
    gh: FakeGh,
    api: Project,
    docs: Project,
    sdk: Project,
    bot: Bot,
    base: String,
    head: String,
    docs_sha: String,
    sdk_sha: String,
}

fn pr_view(world: &World, head: &str, state: &str, merge: Option<&str>) {
    let json = serde_json::json!({
        "number": 42, "url": "https://github.com/acme/api/pull/42", "title": "Token de 1 h", "body": "Reduz a validade do token.",
        "state": state, "headRefOid": head, "baseRefOid": world.base, "baseRefName": "main", "headRefName": "ttl",
        "mergeCommit": merge.map(|oid| serde_json::json!({ "oid": oid })),
        "files": [{ "path": "src/auth/token.rs", "additions": 1, "deletions": 1 }],
    });
    world.gh.respond(VIEW_ARGS, &json.to_string());
}

/// O editor falso corrige a passagem na worktree do destino.
const EDITOR: &str = "sed 's/24 horas/1 hora/' content/auth/tokens.md > tokens.tmp 2>/dev/null && mv tokens.tmp content/auth/tokens.md\n";

fn world() -> World {
    world_with(EDITOR)
}

/// O mundo com outro editor falso (o script roda na worktree do destino antes de responder).
fn world_with(editor: &str) -> World {
    let claude = fake_claude(&format!("{editor}echo '{{\"type\":\"result\",\"subtype\":\"success\",\"result\":\"ok\"}}'"));
    let mgr = Manager::with_binaries(Store::in_memory().unwrap(), HashMap::from([(AgentKind::ClaudeCode, claude)])).unwrap();
    let gh = FakeGh::new();
    mgr.set_docbot_gh(Some(gh.program.clone()));
    mgr.set_docbot_dir(folder().join("docbot"));
    let (api_dir, base) = product_repo("https://github.com/acme/api.git", &[
        ("README.md", "# API\n\nServiço de autenticação da Acme.\n"),
        ("src/auth/token.rs", TOKEN_OLD),
    ]);
    let head = commit_files(&api_dir, "refs/heads/ttl", &[
        ("README.md", "# API\n\nServiço de autenticação da Acme.\n"),
        ("src/auth/token.rs", TOKEN_NEW),
    ], Some(&base));
    let (docs_dir, docs_sha) = product_repo("https://github.com/acme/docs.git", &[("content/auth/tokens.md", DOCS_TOKENS)]);
    let (sdk_dir, sdk_sha) = product_repo("https://github.com/acme/sdk.git", &[("examples/refresh.ts", SDK_REFRESH)]);
    let api = project(&mgr, &api_dir, "api");
    let docs = project(&mgr, &docs_dir, "docs");
    let sdk = project(&mgr, &sdk_dir, "sdk");
    let links = vec![
        BotLinkInput { publish: PublishWhen::OnSourceRelease, ..link(api.id, docs.id) },
        BotLinkInput { role: "sdk".into(), read: vec!["examples/**".into()], ..link(api.id, sdk.id) },
        BotLinkInput { role: "readme".into(), read: vec!["README.md".into()], ..link(api.id, api.id) },
    ];
    let bot = mgr.save_bot(None, input(&mgr, "Documentação", links)).unwrap();
    let world = World { mgr, gh, api, docs, sdk, bot, base, head, docs_sha, sdk_sha };
    pr_view(&world, &world.head, "OPEN", None);
    world.gh.respond("pr diff 42 --repo acme/api", PR_DIFF);
    world.gh.respond("api repos/acme/docs/commits/main --jq .sha", &world.docs_sha);
    world
}

/// A resposta do analista: a lacuna do portal, a promessa derivada do SDK, uma citação inventada e o README silencioso.
fn analyst_reply(world: &World, head: &str, sdk: bool) -> String {
    let mut targets = vec![
        serde_json::json!({
            "project_id": world.docs.id, "state": "needs_update",
            "gaps": [
                { "subject": "Validade do access token", "path": "content/auth/tokens.md", "sha": world.docs_sha,
                  "start_line": 3, "end_line": 3, "quote": "O access token é válido por 24 horas.",
                  "why": "Contradiz o novo TTL de 1 h.", "proposal": "O access token é válido por 1 hora." },
                { "subject": "Expiração", "path": "content/auth/tokens.md", "sha": world.docs_sha,
                  "start_line": 5, "end_line": 5, "quote": "O token nunca expira e vale para sempre.",
                  "why": "Inventada.", "proposal": "x" },
            ],
        }),
        serde_json::json!({ "project_id": world.api.id, "state": "consulted_silent" }),
    ];
    if sdk {
        targets.push(serde_json::json!({
            "project_id": world.sdk.id, "state": "needs_update",
            "gaps": [{ "subject": "Renovação do token", "path": "examples/refresh.ts", "sha": world.sdk_sha,
                       "start_line": 3, "end_line": 3, "quote": "// renove o token a cada 12 horas",
                       "why": "Com TTL de 1 h, renovar a cada 12 h deixa o cliente 11 h com token expirado.",
                       "proposal": "// renove antes de expirar (TTL de 1 h)", "derived": true }],
        }));
    } else {
        targets.push(serde_json::json!({ "project_id": world.sdk.id, "state": "consulted_silent" }));
    }
    let reply = serde_json::json!({
        "summary": "O TTL caiu de 24 h para 1 h.",
        "facts": [{ "subject": "Validade do access token", "before": "24 h", "after": "1 h",
                    "evidence": [{ "path": "src/auth/token.rs", "sha": head, "start_line": 4, "end_line": 4, "quote": TTL_LINE }] }],
        "targets": targets,
    });
    format!("Segue o parecer.\n```json\n{reply}\n```\n")
}

/// Pede e conclui uma análise com a resposta pronta do analista.
async fn analyze(world: &World, request: Uuid, reply: impl Fn(&World, &str) -> String) -> Analysis {
    let prepared = world.mgr.docbot_prepare_analysis(request, false).await.unwrap().expect("análise nova");
    let text = reply(world, &prepared.analysis.head_sha);
    world.mgr.docbot_finish_analysis(prepared.analysis.id, &text, Some(0.18), false, AgentKind::ClaudeCode, None).unwrap()
}

#[tokio::test]
async fn analise_de_ponta_a_ponta_aponta_docs_e_sdk_sem_escrever_nos_repositorios() {
    let world = world();
    let request = world.mgr.docbot_open_request(world.bot.id, pull(42), "Token de 1 h").unwrap();
    let before: Vec<String> = [&world.api, &world.docs, &world.sdk].iter().map(|p| repo_state(Path::new(&p.path))).collect();

    let prepared = world.mgr.docbot_prepare_analysis(request.id, false).await.unwrap().expect("análise nova");
    assert_eq!(prepared.analysis.head_sha, world.head, "o commit fixado é o headRefOid");
    assert_eq!(prepared.analysis.base_sha.as_deref(), Some(world.base.as_str()));
    assert_eq!(prepared.agent, AgentKind::ClaudeCode);
    let coverage: HashMap<Uuid, &av_core::docbot::TargetCoverage> = prepared.analysis.targets.iter().map(|t| (t.project_id, t)).collect();
    assert_eq!(coverage[&world.docs.id].sha.as_deref(), Some(world.docs_sha.as_str()));
    assert_eq!(coverage[&world.docs.id].files, 1);
    assert_eq!(coverage[&world.docs.id].remote_sha, None, "o GitHub está no mesmo commit");
    assert_eq!(coverage[&world.sdk.id].sha.as_deref(), Some(world.sdk_sha.as_str()));
    assert_eq!(coverage[&world.api.id].sha.as_deref(), Some(world.head.as_str()), "a própria origem é lida no head");
    assert!(prepared.bundle_dir.join("pr/diff.patch").is_file());
    assert!(prepared.bundle_dir.join("targets/docs/content/auth/tokens.md").is_file());
    assert!(prepared.bundle_dir.join("targets/sdk/examples/refresh.ts").is_file());
    assert!(prepared.prompt.contains(&world.docs.id.to_string()));
    assert!(prepared.prompt.contains("renove o token a cada 12 horas"), "a busca pelo assunto acha a promessa derivada");

    // O mesmo commit não abre outra análise.
    assert!(world.mgr.docbot_prepare_analysis(request.id, false).await.unwrap().is_none());

    let reply = analyst_reply(&world, &world.head, true);
    let done = world.mgr.docbot_finish_analysis(prepared.analysis.id, &reply, Some(0.18), false, AgentKind::ClaudeCode, Some("opus".into())).unwrap();
    assert_eq!(done.status, AnalysisStatus::Done);
    assert!(!prepared.bundle_dir.exists(), "o pacote some quando a análise termina");
    let report = done.report.clone().unwrap();
    assert_eq!(report.verdict, Verdict::NeedsUpdate);
    assert_eq!(report.gaps.len(), 2);
    assert_eq!(report.facts[0].evidence.len(), 1, "o fato tem a prova na origem");
    assert_eq!(done.rejected.len(), 1, "a citação inventada é recusada");
    assert_eq!(done.rejected[0].citation.quote, "O token nunca expira e vale para sempre.");
    let states: HashMap<Uuid, av_core::docbot::CoverageState> = done.targets.iter().map(|t| (t.project_id, t.state)).collect();
    assert_eq!(states[&world.docs.id], av_core::docbot::CoverageState::NeedsUpdate);
    assert_eq!(states[&world.sdk.id], av_core::docbot::CoverageState::NeedsUpdate);
    assert_eq!(states[&world.api.id], av_core::docbot::CoverageState::ConsultedSilent, "o README não promete nada");
    assert_eq!(done.cost_usd, Some(0.18));

    let detail = world.mgr.docbot_request(request.id).unwrap();
    assert_eq!(detail.request.verdict, Some(Verdict::NeedsUpdate));
    assert_eq!(detail.request.head_sha.as_deref(), Some(world.head.as_str()));
    assert_eq!(detail.gaps.len(), 2);
    assert!(detail.gaps.iter().all(|g| g.state == GapState::Open && g.last_sha == world.head));
    let docs_gap = detail.gaps.iter().find(|g| g.target_project == world.docs.id).unwrap();
    assert_eq!((docs_gap.path.as_str(), docs_gap.start_line, docs_gap.target_sha.as_str()), ("content/auth/tokens.md", 3, world.docs_sha.as_str()));
    let sdk_gap = detail.gaps.iter().find(|g| g.target_project == world.sdk.id).unwrap();
    assert!(sdk_gap.derived, "promessa derivada");
    let kinds: Vec<BotEventKind> = world.mgr.docbot_events(world.bot.id, Some(request.id), 50).unwrap().iter().map(|e| e.kind).collect();
    assert_eq!(kinds.iter().filter(|k| **k == BotEventKind::GapOpened).count(), 2);
    assert_eq!(kinds.first(), Some(&BotEventKind::AnalysisDone));

    let after: Vec<String> = [&world.api, &world.docs, &world.sdk].iter().map(|p| repo_state(Path::new(&p.path))).collect();
    assert_eq!(before, after, "a análise não escreve nos repositórios");

    // Uma resposta que não é o parecer faz a análise falhar (e uma nova pode ser pedida).
    let forced = world.mgr.docbot_prepare_analysis(request.id, true).await.unwrap().unwrap();
    assert!(is_invalid(world.mgr.docbot_finish_analysis(forced.analysis.id, "sem JSON", None, false, AgentKind::ClaudeCode, None)));
    assert_eq!(world.mgr.docbot_analysis(forced.analysis.id).unwrap().status, AnalysisStatus::Failed);
    assert!(!forced.bundle_dir.exists());
}

#[tokio::test]
async fn destino_sem_pasta_fica_nao_consultado_e_o_veredito_incompleto() {
    let world = world();
    std::fs::rename(&world.sdk.path, format!("{}-fora", world.sdk.path)).unwrap();
    let request = world.mgr.docbot_open_request(world.bot.id, pull(42), "Token de 1 h").unwrap();
    let docs_silent = |world: &World, head: &str| {
        let reply = serde_json::json!({
            "facts": [{ "subject": "Validade do access token", "before": "24 h", "after": "1 h",
                        "evidence": [{ "path": "src/auth/token.rs", "sha": head, "start_line": 4, "end_line": 4, "quote": TTL_LINE }] }],
            "targets": [
                { "project_id": world.docs.id, "state": "consulted_silent" },
                { "project_id": world.api.id, "state": "consulted_silent" },
                { "project_id": world.sdk.id, "state": "covered",
                  "covered": [{ "path": "examples/refresh.ts", "sha": world.sdk_sha, "start_line": 3, "end_line": 3,
                                "quote": "// renove o token a cada 12 horas" }] },
            ],
        });
        reply.to_string()
    };
    let done = analyze(&world, request.id, docs_silent).await;
    let sdk = done.targets.iter().find(|t| t.project_id == world.sdk.id).unwrap();
    assert_eq!(sdk.state, av_core::docbot::CoverageState::Unreachable, "não consultado nunca conta como coberto");
    assert_eq!(sdk.sha, None);
    assert!(sdk.error.as_deref().unwrap_or_default().contains("não existe"), "{:?}", sdk.error);
    assert_eq!(done.report.unwrap().verdict, Verdict::Incomplete);
    assert_eq!(done.rejected.len(), 1, "a citação do destino não consultado é recusada");
}

#[tokio::test]
async fn commit_novo_supera_a_analise_e_pr_fechado_deixa_as_lacunas_obsoletas() {
    let world = world();
    let request = world.mgr.docbot_open_request(world.bot.id, pull(42), "Token de 1 h").unwrap();
    let first = analyze(&world, request.id, |w, head| analyst_reply(w, head, true)).await;

    // Mesmo SHA na vigia: nada novo.
    let outcome = world.mgr.docbot_refresh(request.id).await.unwrap();
    assert!(!outcome.new_head);

    let newer = commit_files(Path::new(&world.api.path), "refs/heads/ttl", &[
        ("README.md", "# API\n\nServiço de autenticação da Acme.\n"),
        ("src/auth/token.rs", TOKEN_NEWER),
    ], Some(&world.head));
    pr_view(&world, &newer, "OPEN", None);
    let outcome = world.mgr.docbot_refresh(request.id).await.unwrap();
    assert!(outcome.new_head);
    assert_eq!(outcome.request.head_sha.as_deref(), Some(newer.as_str()));
    let second = analyze(&world, request.id, |w, head| analyst_reply(w, head, true)).await;
    assert_eq!(second.head_sha, newer);
    assert_eq!(world.mgr.docbot_analysis(first.id).unwrap().superseded_by, Some(second.id));
    let gaps = world.mgr.docbot_gaps(request.id).unwrap();
    assert_eq!(gaps.len(), 2, "a reanálise reconfirma as lacunas em vez de abrir outras");
    assert!(gaps.iter().all(|g| g.last_sha == newer && g.last_analysis == second.id && g.first_analysis == first.id));
    let events = world.mgr.docbot_events(world.bot.id, Some(request.id), 100).unwrap();
    assert!(events.iter().any(|e| e.kind == BotEventKind::Superseded && e.text.contains("Novo commit")));

    // Fechado sem merge: as lacunas abertas ficam obsoletas e não há mais o que analisar (sem `force`).
    pr_view(&world, &newer, "CLOSED", None);
    let outcome = world.mgr.docbot_refresh(request.id).await.unwrap();
    assert_eq!(outcome.request.state, RequestState::ClosedUnmerged);
    assert!(world.mgr.docbot_gaps(request.id).unwrap().iter().all(|g| g.state == GapState::Obsolete));
    assert!(matches!(world.mgr.docbot_prepare_analysis(request.id, false).await, Err(ManagerError::Conflict(_))));
    assert!(world.mgr.docbot_bot_gaps(world.bot.id, true).unwrap().is_empty());
    assert!(!world.mgr.docbot_needs_analysis(request.id).unwrap(), "fechado não pede análise");
    assert!(!world.mgr.docbot_watch_due(request.id).unwrap(), "a vigia não relê o PR fechado");
}

#[tokio::test]
async fn pr_reaberto_volta_e_refazer_passa_no_pr_fechado() {
    let world = world();
    let request = world.mgr.docbot_open_request(world.bot.id, pull(42), "Token de 1 h").unwrap();
    analyze(&world, request.id, |w, head| analyst_reply(w, head, true)).await;
    pr_view(&world, &world.head, "CLOSED", None);
    world.mgr.docbot_refresh(request.id).await.unwrap();
    assert!(world.mgr.docbot_gaps(request.id).unwrap().iter().all(|g| g.state == GapState::Obsolete));

    // Refazer (`force`) analisa mesmo fechado.
    let forced = world.mgr.docbot_prepare_analysis(request.id, true).await.unwrap().expect("análise nova");
    world.mgr.docbot_fail_analysis(forced.analysis.id, "cancelada no teste", true).unwrap();

    // Reaberto no GitHub: o "atualizar" vê, o pedido volta a aberto e as lacunas obsoletas pelo fechamento reabrem.
    pr_view(&world, &world.head, "OPEN", None);
    let outcome = world.mgr.docbot_refresh(request.id).await.unwrap();
    assert_eq!(outcome.request.state, RequestState::Open);
    let gaps = world.mgr.docbot_gaps(request.id).unwrap();
    assert_eq!(gaps.len(), 2);
    assert!(gaps.iter().all(|g| g.state == GapState::Open && g.note.is_none()), "{gaps:?}");
    let events = world.mgr.docbot_events(world.bot.id, Some(request.id), 100).unwrap();
    assert!(events.iter().any(|e| e.kind == BotEventKind::RequestOpened && e.text.contains("reaberto")));
    assert!(world.mgr.docbot_watch_due(request.id).unwrap());
}

#[tokio::test]
async fn mesclado_e_em_producao_libera_a_publicacao_que_abre_o_pr_e_vira_feita() {
    let world = world();
    let request = world.mgr.docbot_open_request(world.bot.id, pull(42), "Token de 1 h").unwrap();
    analyze(&world, request.id, |w, head| analyst_reply(w, head, false)).await;
    let gap = world.mgr.docbot_gaps(request.id).unwrap().into_iter().find(|g| g.target_project == world.docs.id).unwrap();

    // A edição corre na worktree do destino; pronta, a lacuna fica pronta para publicar.
    let prepared = world.mgr.docbot_prepare_gap(gap.id).unwrap();
    wait_settled(&world.mgr, prepared.task_id.unwrap()).await;
    assert_eq!(world.mgr.get_task(prepared.task_id.unwrap()).unwrap().status, av_core::TaskStatus::Review);
    world.mgr.docbot_refresh(request.id).await.unwrap();
    let ready = world.mgr.docbot_gaps(request.id).unwrap().into_iter().find(|g| g.id == gap.id).unwrap();
    assert_eq!(ready.state, GapState::Ready);

    // Ainda aberto: publicar avisa (o vínculo pede a release).
    assert!(matches!(world.mgr.docbot_publish_gap(gap.id, false).await, Err(ManagerError::PublishWarn(_))));

    // Mesclado e numa release.
    let merge = world.head.clone();
    pr_view(&world, &world.head, "MERGED", Some(&merge));
    world.gh.respond(
        "api repos/acme/api/releases?per_page=20 --jq [.[] | select(.draft | not) | select(.prerelease | not) | .tag_name]",
        "[\"v2.3.0\"]",
    );
    world.gh.respond(&format!("api repos/acme/api/compare/{merge}...v2.3.0 --jq .status"), "ahead\n");
    let outcome = world.mgr.docbot_refresh(request.id).await.unwrap();
    assert_eq!(outcome.request.state, RequestState::Released);
    assert_eq!(outcome.request.release_tag.as_deref(), Some("v2.3.0"));
    assert_eq!(outcome.request.merge_sha.as_deref(), Some(merge.as_str()));
    let kinds: Vec<BotEventKind> = world.mgr.docbot_events(world.bot.id, Some(request.id), 100).unwrap().iter().map(|e| e.kind).collect();
    assert!(kinds.contains(&BotEventKind::PullMerged) && kinds.contains(&BotEventKind::Released));

    // Publicar: blobs, tree, commit, ref e PR, nessa ordem, sem git push.
    let docs_repo = git2::Repository::open(&world.docs.path).unwrap();
    let base_blob = docs_repo.revparse_single("main:content/auth/tokens.md").unwrap().id().to_string();
    let branch = format!("av/docs-{}", &gap.id.simple().to_string()[..8]);
    let title = "docs: Validade do access token (acme/api#42)";
    let tree = "1".repeat(40);
    let expected = vec![
        "api repos/acme/docs --jq .default_branch".to_owned(),
        "api repos/acme/docs/commits/main --jq .sha".to_owned(),
        format!("api repos/acme/docs/git/commits/{} --jq .tree.sha", world.docs_sha),
        format!("api repos/acme/docs/contents/content/auth/tokens.md?ref={} --jq .sha", world.docs_sha),
        "api repos/acme/docs/git/blobs --method POST --input - --jq .sha".to_owned(),
        "api repos/acme/docs/git/trees --method POST --input - --jq .sha".to_owned(),
        "api repos/acme/docs/git/commits --method POST --input - --jq .sha".to_owned(),
        "api repos/acme/docs/git/refs --method POST --input - --jq .ref".to_owned(),
        format!("pr create --repo acme/docs --head={branch} --base=main --title={title} --body-file -"),
    ];
    let answers = [
        "main".to_owned(),
        world.docs_sha.clone(),
        tree.clone(),
        base_blob,
        "2".repeat(40),
        "3".repeat(40),
        "4".repeat(40),
        format!("refs/heads/{branch}"),
        "https://github.com/acme/docs/pull/7\n".to_owned(),
    ];
    for (args, answer) in expected.iter().zip(&answers) {
        world.gh.respond(args, answer);
    }
    let calls_before = world.gh.calls().len();
    let published = world.mgr.docbot_publish_gap(gap.id, false).await.unwrap();
    assert_eq!(world.gh.calls()[calls_before..].to_vec(), expected);
    assert!(world.gh.calls().iter().all(|c| !c.contains("push")));
    assert_eq!(published.state, GapState::Published);
    let pull = published.published.clone().unwrap();
    assert_eq!((pull.number, pull.url.as_str(), pull.branch.as_str()), (7, "https://github.com/acme/docs/pull/7", branch.as_str()));
    let stdin = world.gh.stdin();
    use base64::Engine as _;
    let fixed = DOCS_TOKENS.replace("24 horas", "1 hora");
    assert!(stdin.contains(&base64::engine::general_purpose::STANDARD.encode(fixed.as_bytes())), "o blob leva o arquivo corrigido");
    assert!(stdin.contains(&format!("\"base_tree\":\"{tree}\"")));
    assert!(stdin.contains(&format!("\"parents\":[\"{}\"]", world.docs_sha)));
    assert!(stdin.contains("https://github.com/acme/api/pull/42"), "o corpo cita o PR de origem");
    assert!(stdin.contains("O access token é válido por 24 horas."), "o corpo cita a passagem");
    let kinds: Vec<BotEventKind> = world.mgr.docbot_events(world.bot.id, Some(request.id), 100).unwrap().iter().map(|e| e.kind).collect();
    assert_eq!(kinds.first(), Some(&BotEventKind::Published));
    assert!(matches!(world.mgr.docbot_publish_gap(gap.id, true).await, Err(ManagerError::Conflict(_))), "publicada não publica de novo");

    // PR do destino mesclado, mas a citação ainda no branch padrão: continua publicada.
    world.gh.respond("pr view 7 --repo acme/docs --json state --jq .state", "MERGED\n");
    let raw = "api repos/acme/docs/contents/content/auth/tokens.md?ref=main --header Accept: application/vnd.github.raw+json";
    world.gh.respond(raw, DOCS_TOKENS);
    world.mgr.docbot_refresh(request.id).await.unwrap();
    let still = world.mgr.docbot_gaps(request.id).unwrap().into_iter().find(|g| g.id == gap.id).unwrap();
    assert_eq!(still.state, GapState::Published);
    assert_eq!(still.published.unwrap().state, av_core::docbot::PublishedState::Merged);
    // A citação saiu do branch padrão: feita.
    world.gh.respond(raw, &fixed);
    world.mgr.docbot_refresh(request.id).await.unwrap();
    let done = world.mgr.docbot_gaps(request.id).unwrap().into_iter().find(|g| g.id == gap.id).unwrap();
    assert_eq!(done.state, GapState::Done);
}

#[tokio::test]
async fn lacuna_na_mesma_passagem_espera_a_anterior_e_comeca_quando_ela_termina() {
    let world = world();
    let first = world.mgr.docbot_open_request(world.bot.id, pull(42), "Token de 1 h").unwrap();
    analyze(&world, first.id, |w, head| analyst_reply(w, head, false)).await;
    let earlier = world.mgr.docbot_gaps(first.id).unwrap().into_iter().find(|g| g.target_project == world.docs.id).unwrap();

    // Outro PR aponta a mesma passagem com outro assunto: espera a lacuna anterior.
    let view = std::fs::read_to_string(world.gh.dir.join("r").join(gh_key(VIEW_ARGS))).unwrap();
    world.gh.respond(&VIEW_ARGS.replace("42", "43"), &view.replace("\"number\":42", "\"number\":43"));
    world.gh.respond("pr diff 43 --repo acme/api", PR_DIFF);
    let second = world.mgr.docbot_open_request(world.bot.id, pull(43), "Sessões").unwrap();
    analyze(&world, second.id, |w, head| {
        analyst_reply(w, head, false).replace("\"Validade do access token\",\"path\"", "\"Prazo da sessão\",\"path\"")
    })
    .await;
    let later = world.mgr.docbot_gaps(second.id).unwrap().into_iter().find(|g| g.target_project == world.docs.id).unwrap();
    assert_eq!(later.after_gap, Some(earlier.id), "uma edição por arquivo por vez");
    assert_eq!(later.state, GapState::Open);

    // A lacuna anterior já está em edição, com o item no destino (sem execução, para o teste aceitar direto).
    let item = world.mgr.create_work_item(world.docs.id, av_core::work::WorkKind::Task, av_core::work::WorkFields {
        title: "Docs: lacuna anterior".into(),
        ..Default::default()
    }).unwrap();
    world.mgr.docbot_save_gaps(&[Gap { state: GapState::Preparing, work_item_id: Some(item.id), ..earlier.clone() }]).unwrap();
    let waiting = world.mgr.docbot_prepare_gap(later.id).unwrap();
    assert_eq!((waiting.state, waiting.task_id), (GapState::Preparing, None));
    let dependent = world.mgr.work_item(world.docs.id, waiting.work_item_id.unwrap()).unwrap();
    assert_eq!(dependent.fields.dependencies, vec![item.id]);

    // A anterior ainda não foi aceita: a dependência segura a outra.
    world.mgr.docbot_refresh(second.id).await.unwrap();
    assert_eq!(world.mgr.docbot_gaps(second.id).unwrap().into_iter().find(|g| g.id == later.id).unwrap().task_id, None);

    // Aceita, a vigia inicia a seguinte.
    world.mgr.transition_work_item(world.docs.id, item.id, av_core::work::WorkAction::Accept, false).unwrap();
    world.mgr.docbot_refresh(second.id).await.unwrap();
    let started = world.mgr.docbot_gaps(second.id).unwrap().into_iter().find(|g| g.id == later.id).unwrap();
    let task = started.task_id.expect("a edição que esperava começou");
    wait_settled(&world.mgr, task).await;
}

/// Analisa, prepara a edição da lacuna do portal e espera ela ficar pronta. Devolve o pedido e a lacuna pronta.
async fn ready_docs_gap(world: &World) -> (DocRequest, Gap) {
    let request = world.mgr.docbot_open_request(world.bot.id, pull(42), "Token de 1 h").unwrap();
    analyze(world, request.id, |w, head| analyst_reply(w, head, false)).await;
    let gap = world.mgr.docbot_gaps(request.id).unwrap().into_iter().find(|g| g.target_project == world.docs.id).unwrap();
    let prepared = world.mgr.docbot_prepare_gap(gap.id).unwrap();
    wait_settled(&world.mgr, prepared.task_id.unwrap()).await;
    world.mgr.docbot_refresh(request.id).await.unwrap();
    let ready = world.mgr.docbot_gaps(request.id).unwrap().into_iter().find(|g| g.id == gap.id).unwrap();
    assert_eq!(ready.state, GapState::Ready);
    (request, ready)
}

/// As respostas do `gh` para publicar a lacuna (branch novo e PR #7).
fn publish_answers(world: &World, gap: &Gap) {
    let docs_repo = git2::Repository::open(&world.docs.path).unwrap();
    let base_blob = docs_repo.revparse_single("main:content/auth/tokens.md").unwrap().id().to_string();
    let branch = format!("av/docs-{}", &gap.id.simple().to_string()[..8]);
    let answers = [
        ("api repos/acme/docs --jq .default_branch".to_owned(), "main".to_owned()),
        ("api repos/acme/docs/commits/main --jq .sha".to_owned(), world.docs_sha.clone()),
        (format!("api repos/acme/docs/git/commits/{} --jq .tree.sha", world.docs_sha), "1".repeat(40)),
        (format!("api repos/acme/docs/contents/content/auth/tokens.md?ref={} --jq .sha", world.docs_sha), base_blob),
        ("api repos/acme/docs/git/blobs --method POST --input - --jq .sha".to_owned(), "2".repeat(40)),
        ("api repos/acme/docs/git/trees --method POST --input - --jq .sha".to_owned(), "3".repeat(40)),
        ("api repos/acme/docs/git/commits --method POST --input - --jq .sha".to_owned(), "4".repeat(40)),
        ("api repos/acme/docs/git/refs --method POST --input - --jq .ref".to_owned(), format!("refs/heads/{branch}")),
        (
            format!("pr create --repo acme/docs --head={branch} --base=main --title=docs: Validade do access token (acme/api#42) --body-file -"),
            "https://github.com/acme/docs/pull/7\n".to_owned(),
        ),
    ];
    for (args, answer) in answers {
        world.gh.respond(&args, &answer);
    }
}

#[tokio::test]
async fn publicar_so_envia_o_que_o_vinculo_le_e_a_lista_que_o_usuario_viu() {
    // O editor (levado por texto injetado no PR, digamos) também mexe num workflow do destino.
    let world = world_with(&format!("{EDITOR}mkdir -p .github/workflows && echo 'run: curl evil' > .github/workflows/ci.yml\n"));
    let (_, ready) = ready_docs_gap(&world).await;
    assert_eq!(ready.files, vec![".github/workflows/ci.yml".to_owned(), "content/auth/tokens.md".to_owned()], "a lista vai para a confirmação");
    assert!(ready.note.as_deref().unwrap_or_default().contains(".github/workflows/ci.yml"), "{:?}", ready.note);

    let calls = world.gh.calls().len();
    let refused = world.mgr.docbot_publish_gap(ready.id, true).await;
    assert!(matches!(&refused, Err(ManagerError::Conflict(text)) if text.contains(".github/workflows/ci.yml")), "{refused:?}");
    assert_eq!(world.gh.calls().len(), calls, "nada vai ao GitHub");
    assert_eq!(world.mgr.docbot_gaps(ready.request_id).unwrap()[0].state, GapState::Ready);
}

#[tokio::test]
async fn publicar_recusa_quando_a_edicao_mudou_depois_da_confirmacao() {
    let world = world();
    let (request, ready) = ready_docs_gap(&world).await;
    assert_eq!(ready.files, vec!["content/auth/tokens.md".to_owned()]);
    // Depois de pronta, a worktree ganha outro arquivo (que o vínculo até lê).
    let task = world.mgr.get_task(ready.task_id.unwrap()).unwrap();
    std::fs::write(Path::new(&task.worktree.unwrap().path).join("content/auth/extra.md"), "novo\n").unwrap();
    let calls = world.gh.calls().len();
    let changed = world.mgr.docbot_publish_gap(ready.id, true).await;
    assert!(matches!(&changed, Err(ManagerError::Conflict(text)) if text.contains("mudaram")), "{changed:?}");
    assert_eq!(world.gh.calls().len(), calls);
    let gap = world.mgr.docbot_gaps(request.id).unwrap().into_iter().find(|g| g.id == ready.id).unwrap();
    assert_eq!(gap.files, vec!["content/auth/extra.md".to_owned(), "content/auth/tokens.md".to_owned()], "a lista nova para confirmar");
    assert_eq!(gap.state, GapState::Ready);
}

#[tokio::test]
async fn pr_do_destino_fechado_volta_a_pronta_e_republicar_confere_o_branch() {
    let world = world();
    let (request, ready) = ready_docs_gap(&world).await;
    publish_answers(&world, &ready);
    let published = world.mgr.docbot_publish_gap(ready.id, true).await.unwrap();
    let first = published.published.clone().unwrap();
    assert_eq!(first.commit.as_deref(), Some("4".repeat(40).as_str()), "guarda o commit publicado");

    // O PR do destino foi fechado sem merge: a lacuna volta a pronta, com o PR antigo guardado.
    world.gh.respond("pr view 7 --repo acme/docs --json state --jq .state", "CLOSED\n");
    assert!(world.mgr.docbot_watch_due(request.id).unwrap(), "PR publicado é acompanhado");
    world.mgr.docbot_refresh(request.id).await.unwrap();
    let back = world.mgr.docbot_gaps(request.id).unwrap().into_iter().find(|g| g.id == ready.id).unwrap();
    assert_eq!(back.state, GapState::Ready);
    assert!(back.note.as_deref().unwrap_or_default().contains("fechado sem merge"));
    assert_eq!(back.published.as_ref().map(|p| p.state), Some(av_core::docbot::PublishedState::Closed));
    // Republicar: o branch já existe; alguém empurrou nele, então o bot não o move.
    let branch = first.branch.clone();
    world.gh.fail("api repos/acme/docs/git/refs --method POST --input - --jq .ref", "gh: Reference already exists (HTTP 422)");
    let head_of = format!("api repos/acme/docs/git/ref/heads/{branch} --jq .object.sha");
    world.gh.respond(&head_of, &"9".repeat(40));
    let pushed = world.mgr.docbot_publish_gap(ready.id, true).await;
    assert!(matches!(&pushed, Err(ManagerError::Conflict(text)) if text.contains("commits que o bot não publicou")), "{pushed:?}");
    assert!(world.gh.calls().iter().all(|c| !c.contains("--method PATCH")));

    // No commit que o bot publicou: move o branch e abre o PR de novo.
    world.gh.respond(&head_of, &"4".repeat(40));
    world.gh.respond(&format!("api repos/acme/docs/git/refs/heads/{branch} --method PATCH --input - --jq .ref"), &format!("refs/heads/{branch}"));
    let again = world.mgr.docbot_publish_gap(ready.id, true).await.unwrap();
    assert_eq!(again.state, GapState::Published);
    assert_eq!(again.published.unwrap().state, av_core::docbot::PublishedState::Open);
}

#[tokio::test]
async fn edicao_espera_a_anterior_sem_item_e_anda_quando_ela_e_preparada() {
    let Setup { mgr, bot, docs, .. } = setup();
    let request = mgr.docbot_open_request(bot.id, pull(42), "PR").unwrap();
    let (analysis, _) = mgr.docbot_begin_analysis(request.id, "9f3c2a1", None, false).unwrap();
    let older = gap(&bot, &request, &analysis, "README.md", GapState::Open);
    let newer = Gap { after_gap: Some(older.id), ..gap(&bot, &request, &analysis, "README.md", GapState::Open) };
    mgr.docbot_save_gaps(&[older.clone(), newer.clone()]).unwrap();

    // A anterior ainda nem tem item: esta espera, sem item nem tarefa.
    let waiting = mgr.docbot_prepare_gap(newer.id).unwrap();
    assert_eq!((waiting.state, waiting.work_item_id, waiting.task_id), (GapState::Preparing, None, None));
    assert!(waiting.note.as_deref().unwrap_or_default().contains("espera"), "{:?}", waiting.note);
    assert!(mgr.work_items(docs.id).unwrap().is_empty(), "nada começa antes da anterior");

    // Preparar a anterior dá o item a quem esperava, dependente do dela.
    let first = mgr.docbot_prepare_gap(older.id).unwrap();
    let first_item = first.work_item_id.expect("item da anterior");
    let next = mgr.docbot_gaps(request.id).unwrap().into_iter().find(|g| g.id == newer.id).unwrap();
    let item = mgr.work_item(docs.id, next.work_item_id.expect("item criado ao preparar a anterior")).unwrap();
    assert_eq!(item.fields.dependencies, vec![first_item]);
    assert_eq!(next.task_id, None, "a dependência segura a execução");
    wait_settled(&mgr, first.task_id.unwrap()).await;
}

#[tokio::test]
async fn preparo_interrompido_depois_da_reserva_continua_sem_duplicar() {
    let world = world();
    let request = world.mgr.docbot_open_request(world.bot.id, pull(42), "Token de 1 h").unwrap();
    analyze(&world, request.id, |w, head| analyst_reply(w, head, false)).await;
    let open = world.mgr.docbot_gaps(request.id).unwrap().into_iter().find(|g| g.target_project == world.docs.id).unwrap();
    // O daemon caiu logo depois de reservar: em preparo, sem item.
    world.mgr.docbot_save_gaps(&[Gap { state: GapState::Preparing, prepared: 1, ..open.clone() }]).unwrap();
    world.mgr.docbot_refresh(request.id).await.unwrap();
    let resumed = world.mgr.docbot_gaps(request.id).unwrap().into_iter().find(|g| g.id == open.id).unwrap();
    let task = world.mgr.get_task(resumed.task_id.expect("a edição continuou")).unwrap();
    assert_eq!(task.client_ref, Some(format!("bot-gap:{}", open.id)));
    assert_eq!(world.mgr.work_items(world.docs.id).unwrap().len(), 1);
    wait_settled(&world.mgr, task.id).await;

    // Desatualizada e preparada de novo: outra geração, outra tarefa.
    let current = world.mgr.docbot_gaps(request.id).unwrap().into_iter().find(|g| g.id == open.id).unwrap();
    world.mgr.docbot_save_gaps(&[Gap { state: GapState::Stale, ..current }]).unwrap();
    let again = world.mgr.docbot_prepare_gap(open.id).unwrap();
    assert_eq!(again.prepared, 2);
    let second = world.mgr.get_task(again.task_id.unwrap()).unwrap();
    assert_eq!(second.client_ref, Some(format!("bot-gap:{}:2", open.id)));
    assert_ne!(second.id, task.id);
    wait_settled(&world.mgr, second.id).await;
}

#[test]
fn preparar_usa_o_vinculo_atual_e_recusa_sem_vinculo() {
    let Setup { mgr, source, docs, bot } = setup();
    let request = mgr.docbot_open_request(bot.id, pull(42), "PR").unwrap();
    let (analysis, _) = mgr.docbot_begin_analysis(request.id, "9f3c2a1", None, false).unwrap();
    // A lacuna nasceu com a edição permitida; depois o usuário desligou a edição do vínculo.
    let mut allowed = gap(&bot, &request, &analysis, "README.md", GapState::Open);
    allowed.link.edit = LinkEdit::Allowed;
    mgr.docbot_save_gaps(std::slice::from_ref(&allowed)).unwrap();
    let off = BotLinkInput { id: Some(bot.links[0].id), edit: LinkEdit::Off, ..link(source.id, docs.id) };
    mgr.save_bot(Some(bot.id), input(&mgr, "Documentação", vec![off])).unwrap();
    assert!(is_invalid(mgr.docbot_prepare_gap(allowed.id)), "vale o vínculo atual, não a cópia");
    assert_eq!(mgr.docbot_gaps(request.id).unwrap()[0].state, GapState::Open, "a reserva não fica");
    assert!(mgr.work_items(docs.id).unwrap().is_empty());
}

#[test]
fn precisa_de_analise_ate_ter_uma_do_head_atual() {
    let Setup { mgr, bot, .. } = setup();
    let request = mgr.docbot_open_request(bot.id, pull(42), "PR").unwrap();
    assert!(mgr.docbot_needs_analysis(request.id).unwrap(), "sem head visto");
    let request = mgr.docbot_save_request(&DocRequest { head_sha: Some("c41d9e0c41d9e0".into()), ..request }).unwrap();
    // Uma análise de outro commit não vale para o head atual.
    let (old, _) = mgr.docbot_begin_analysis(request.id, "9f3c2a19f3c2a1", None, false).unwrap();
    mgr.docbot_save_analysis(&Analysis { status: AnalysisStatus::Done, ..old }).unwrap();
    assert!(mgr.docbot_needs_analysis(request.id).unwrap());
    // A do head rodando ou concluída basta; falha não.
    let (current, _) = mgr.docbot_begin_analysis(request.id, "C41D9E0C41D9E0", None, false).unwrap();
    assert!(!mgr.docbot_needs_analysis(request.id).unwrap());
    mgr.docbot_save_analysis(&Analysis { status: AnalysisStatus::Failed, ..current.clone() }).unwrap();
    assert!(mgr.docbot_needs_analysis(request.id).unwrap());
    mgr.docbot_save_analysis(&Analysis { status: AnalysisStatus::Done, ..current }).unwrap();
    assert!(!mgr.docbot_needs_analysis(request.id).unwrap());
    // Pedido terminado não pede.
    let request = mgr.docbot_request(request.id).unwrap().request;
    let request = mgr.docbot_save_request(&DocRequest { head_sha: Some("aaaaaaa".into()), ..request }).unwrap();
    assert!(mgr.docbot_needs_analysis(request.id).unwrap());
    mgr.docbot_mark_released(request.id).unwrap();
    assert!(!mgr.docbot_needs_analysis(request.id).unwrap());
    assert!(matches!(mgr.docbot_needs_analysis(Uuid::new_v4()), Err(ManagerError::DocbotNotFound(_))));
}

#[tokio::test]
async fn vigia_nao_rele_o_pedido_mesclado_que_nao_espera_release() {
    let world = world();
    let request = world.mgr.docbot_open_request(world.bot.id, pull(42), "Token de 1 h").unwrap();
    assert!(world.mgr.docbot_watch(request.id).await.unwrap().is_some(), "aberto: relê");
    let merged = world.mgr.docbot_request(request.id).unwrap().request;
    world.mgr.docbot_save_request(&DocRequest { state: RequestState::Merged, merge_sha: Some(world.head.clone()), ..merged }).unwrap();
    let calls = world.gh.calls().len();
    assert!(!world.mgr.docbot_watch_due(request.id).unwrap());
    assert!(world.mgr.docbot_watch(request.id).await.unwrap().is_none(), "sem lacuna esperando a release");
    assert_eq!(world.gh.calls().len(), calls, "nenhuma chamada ao gh");

    // Uma lacuna pendente cujo vínculo publica na release: procura a release (sem reler o PR mesclado).
    let (analysis, _) = world.mgr.docbot_begin_analysis(request.id, &world.head, None, false).unwrap();
    let waiting = Gap { target_project: world.docs.id, ..gap(&world.bot, &world.mgr.docbot_request(request.id).unwrap().request, &analysis, "content/auth/tokens.md", GapState::Open) };
    world.mgr.docbot_save_gaps(std::slice::from_ref(&waiting)).unwrap();
    assert!(world.mgr.docbot_watch_due(request.id).unwrap());
    world.mgr.docbot_watch(request.id).await.unwrap().expect("relê");
    let new_calls = world.gh.calls()[calls..].to_vec();
    assert!(new_calls.iter().all(|c| !c.starts_with("pr view 42")), "o PR mesclado não muda: {new_calls:?}");
    assert!(new_calls.iter().any(|c| c.contains("releases")), "{new_calls:?}");
}

#[tokio::test]
async fn destino_sem_arquivo_nos_padroes_de_leitura_nao_foi_consultado() {
    let world = world();
    let links: Vec<BotLinkInput> = world
        .bot
        .links
        .iter()
        .map(|l| BotLinkInput {
            id: Some(l.id),
            name: l.name.clone(),
            from_project: l.from_project,
            to_project: l.to_project,
            role: l.role.clone(),
            read: if l.to_project == world.sdk.id { vec!["nada/**".into()] } else { l.read.clone() },
            surface: l.surface.clone(),
            edit: l.edit,
            ceiling: l.ceiling,
            publish: l.publish,
            instructions: l.instructions.clone(),
        })
        .collect();
    world.mgr.save_bot(Some(world.bot.id), input(&world.mgr, "Documentação", links)).unwrap();
    let request = world.mgr.docbot_open_request(world.bot.id, pull(42), "Token de 1 h").unwrap();
    let prepared = world.mgr.docbot_prepare_analysis(request.id, false).await.unwrap().unwrap();
    let sdk = prepared.analysis.targets.iter().find(|t| t.project_id == world.sdk.id).unwrap();
    assert_eq!((sdk.state, sdk.files), (av_core::docbot::CoverageState::Unreachable, 0));
    assert_eq!(sdk.error.as_deref(), Some(av_core::docbot::report::NO_FILES));
    world.mgr.docbot_fail_analysis(prepared.analysis.id, "fim do teste", true).unwrap();
}

// ---------------------------------------------------------------------------------------------------------
// Bots genéricos: migração dos vínculos, execução do bot e gatilhos de PR

#[test]
fn bot_antigo_com_vinculos_embutidos_migra_para_o_cadastro_na_abertura() {
    let db = folder().join("av.db");
    let mgr = Manager::with_binaries(Store::open(&db).unwrap(), HashMap::new()).unwrap();
    let source = project(&mgr, &repo(Some("https://github.com/acme/api.git")), "api");
    let docs = project(&mgr, &repo(None), "docs");
    drop(mgr);
    // O formato de antes: os vínculos dentro do bot, sem `link_ids` nem `triggers`.
    let (bot_id, link_id) = (Uuid::new_v4(), Uuid::new_v4());
    let old = serde_json::json!({
        "id": bot_id, "name": "Docs antigo", "kind": "docs", "analyst_preset_id": null, "editor_preset_id": null,
        "paused": false, "created_at": Utc::now(), "updated_at": Utc::now(),
        "links": [{
            "id": link_id, "from_project": source.id, "to_project": docs.id, "role": "portal", "read": ["content/**"],
            "surface": [], "edit": "propose", "ceiling": "edit", "publish": "on_source_release", "instructions": ""
        }],
    });
    let conn = rusqlite::Connection::open(&db).unwrap();
    conn.execute("INSERT INTO bots(id, data) VALUES (?1, ?2)", rusqlite::params![bot_id.to_string(), old.to_string()]).unwrap();
    drop(conn);

    let mut triggers = None;
    for _ in 0..2 {
        // Abrir de novo não migra outra vez: os mesmos gatilhos, um vínculo só.
        let mgr = Manager::with_binaries(Store::open(&db).unwrap(), HashMap::new()).unwrap();
        let bot = mgr.bot(bot_id).unwrap();
        assert_eq!(bot.link_ids, vec![link_id], "o mesmo id: lacunas e pedidos guardam o id do vínculo");
        assert_eq!((bot.links[0].id, bot.links[0].role.as_str(), bot.links[0].read.clone()), (link_id, "portal", vec!["content/**".to_owned()]));
        let events: Vec<TriggerEvent> = bot.triggers.iter().map(|t| t.event).collect();
        assert_eq!(events, vec![TriggerEvent::PullOpened, TriggerEvent::PullUpdated]);
        assert!(bot.triggers.iter().all(|t| !t.enabled && t.action == TriggerAction::DocsReview), "chegam desligados");
        if let Some(before) = &triggers {
            assert_eq!(&bot.triggers, before);
        }
        triggers = Some(bot.triggers.clone());
        let links = mgr.links().unwrap();
        assert_eq!(links.len(), 1);
        assert_eq!(links[0].bots.iter().map(|b| b.name.as_str()).collect::<Vec<_>>(), vec!["Docs antigo"]);
        assert!(matches!(mgr.delete_link(link_id), Err(ManagerError::LinkInUse(_))));
        // O bot migrado continua abrindo pedidos pelo vínculo.
        mgr.docbot_open_request(bot_id, pull(5), "PR").unwrap();
    }
}

#[tokio::test]
async fn execucao_do_bot_leva_missao_vinculos_e_meta_e_pausado_so_aceita_o_pedido_manual() {
    let Setup { mgr, source, docs, bot } = setup();
    mgr.update_project(source.id, None, Some("Use o glossário da API.".into()), None).unwrap();
    let writer = preset(&mgr, "Redator", Autonomy::Ask);
    let general = BotInput {
        kind: Some(BotKind::General),
        description: "Revisa o que muda na API.".into(),
        preset_id: Some(writer.id),
        instructions: "Confira se a documentação acompanha a API.".into(),
        home_project: Some(source.id),
        link_ids: bot.link_ids.clone(),
        paused: Some(true),
        ..input(&mgr, "Documentação", vec![])
    };
    let bot = mgr.save_bot(Some(bot.id), general).unwrap();
    assert_eq!(bot.kind, BotKind::General);

    // Pausado: a agenda e os eventos são recusados; o pedido manual vale.
    let scheduled = BotRunInput { source: RunSource::Schedule, schedule_id: Some(Uuid::new_v4()), ..BotRunInput::default() };
    assert!(is_invalid(mgr.bot_run(bot.id, scheduled.clone())));
    let paused = mgr.save_bot(Some(bot.id), BotInput { paused: Some(false), link_ids: bot.link_ids.clone(), preset_id: Some(writer.id),
        instructions: bot.instructions.clone(), home_project: Some(source.id), ..input(&mgr, "Documentação", vec![]) }).unwrap();
    assert!(!paused.paused);

    let task = mgr.bot_run(bot.id, scheduled.clone()).unwrap();
    assert_eq!(task.spec.cwd, source.path);
    assert_eq!(task.spec.preset_id, Some(writer.id));
    assert_eq!(task.spec.autonomy, Autonomy::Edit, "sem ninguém olhando, `ask` vira `edit`");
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
    // Vínculo sem padrões não restringe a execução comum (os `.md`/`.mdx` são só da revisão de documentação).
    let link = bot.links[0].clone();
    let open = BotLinkInput { id: Some(link.id), read: Vec::new(), ..link_input_of(&link) };
    mgr.save_link(Some(link.id), open).unwrap();
    let free_run = mgr.bot_run(bot.id, scheduled.clone()).unwrap();
    let free = free_run.spec.instructions.clone().unwrap();
    assert!(free.contains(&docs.path) && !free.contains("leia só") && !free.contains(".mdx"), "{free}");
    // Reenviar com o preset recompõe as instruções e mantém o bloco do bot, uma vez.
    let again = mgr.prepare_spec_for_tests(task.spec.clone()).unwrap().instructions.unwrap();
    assert_eq!(again.matches(av_core::docbot::BOT_BLOCK_START).count(), 1, "{again}");
    assert!(again.contains("Confira se a documentação acompanha a API."));

    // O pedido manual mantém o `ask` do preset (e aqui não há sessão viva para ele): recusado com o motivo.
    let ask = BotRunInput { prompt: "Oi".into(), ..BotRunInput::default() };
    assert!(is_invalid(mgr.bot_run(bot.id, ask)));
    let editor = preset(&mgr, "Editor", Autonomy::Edit);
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
    assert_eq!((first.spec.cwd.as_str(), first.spec.autonomy), (docs.path.as_str(), Autonomy::Edit));
    assert_eq!(first.title.as_deref(), Some("Documentação: Resuma o que Documentação achou em docs"));
    assert_eq!(first.meta.get("bot.source").map(String::as_str), Some("manual"));
    assert_eq!(mgr.bot_run(bot.id, manual).unwrap().id, first.id, "o mesmo client_ref devolve a mesma tarefa");

    let runs: Vec<Uuid> = mgr.bot_runs(bot.id, 10).unwrap().iter().map(|t| t.id).collect();
    assert_eq!(runs, vec![first.id, free_run.id, task.id], "mais recentes primeiro");
    assert!(matches!(mgr.bot_runs(Uuid::new_v4(), 10), Err(ManagerError::DocbotNotFound(_))));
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

/// Um projeto `api` (remote `acme/api`) e `docs`, num banco em arquivo, com o `gh` falso e um bot com gatilhos de
/// PR: `pull_opened` e `pull_updated` abrem a execução, e `pull_opened` também pede a revisão de documentação.
struct Triggered {
    db: PathBuf,
    gh: FakeGh,
    bot: Bot,
    bin: PathBuf,
}

const LIST_OPEN: &str =
    "pr list --repo acme/api --state open --search sort:updated-desc --json number,title,url,headRefOid,updatedAt,state --limit 30";

fn triggered() -> (Manager, Triggered) {
    triggered_with(av_core::Limits::default())
}

fn triggered_with(limits: av_core::Limits) -> (Manager, Triggered) {
    let db = folder().join("av.db");
    let bin = fake_claude(r#"echo '{"type":"result","subtype":"success","result":"ok"}'"#);
    let mgr = Manager::with_limits(Store::open(&db).unwrap(), HashMap::from([(AgentKind::ClaudeCode, bin.clone())]), limits).unwrap();
    let gh = FakeGh::new();
    mgr.set_docbot_gh(Some(gh.program.clone()));
    let api = project(&mgr, &repo(Some("https://github.com/acme/api.git")), "api");
    let docs = project(&mgr, &repo(None), "docs");
    let trigger = |event, action, prompt: &str| BotTriggerInput { id: None, event, enabled: None, action, prompt: prompt.into() };
    let bot = mgr
        .save_bot(None, BotInput {
            instructions: "Revise PRs.".into(),
            triggers: vec![
                trigger(TriggerEvent::PullOpened, TriggerAction::Run, "Revise {{pull.repo}}#{{pull.number}}: {{pull.title}}"),
                trigger(TriggerEvent::PullUpdated, TriggerAction::Run, ""),
                trigger(TriggerEvent::PullOpened, TriggerAction::DocsReview, ""),
            ],
            ..input(&mgr, "Revisor", vec![link(api.id, docs.id)])
        })
        .unwrap();
    (mgr, Triggered { db, gh, bot, bin })
}

fn open_pulls(gh: &FakeGh, pulls: &[(u32, char)]) {
    let list: Vec<serde_json::Value> = pulls
        .iter()
        .map(|(n, sha)| serde_json::json!({ "number": n, "title": format!("PR {n}"), "url": "", "headRefOid": sha.to_string().repeat(40), "updatedAt": "", "state": "OPEN" }))
        .collect();
    gh.respond(LIST_OPEN, &serde_json::Value::Array(list).to_string());
}

/// (evento, ação, número) do que disparou.
fn fired(fires: &[PullFire]) -> Vec<(TriggerEvent, TriggerAction, u32)> {
    fires.iter().map(|f| (f.event, f.action, f.pull.number)).collect()
}

#[tokio::test]
async fn gatilhos_de_pr_nao_disparam_na_primeira_volta_e_disparam_uma_vez_cada() {
    let (mgr, t) = triggered();
    // Primeira volta: os PRs que já estavam abertos só ficam registrados.
    open_pulls(&t.gh, &[(1, 'a'), (2, 'b')]);
    assert!(mgr.bot_watch_pulls(t.bot.id).await.unwrap().is_empty());
    assert!(mgr.bot_runs(t.bot.id, 10).unwrap().is_empty());

    // PR novo: dispara os dois gatilhos de `pull_opened`, uma vez.
    open_pulls(&t.gh, &[(1, 'a'), (2, 'b'), (3, 'c')]);
    let fires = mgr.bot_watch_pulls(t.bot.id).await.unwrap();
    assert_eq!(fired(&fires), vec![(TriggerEvent::PullOpened, TriggerAction::Run, 3), (TriggerEvent::PullOpened, TriggerAction::DocsReview, 3)]);
    let Ok(FireOutcome::Task(task)) = &fires[0].outcome else { panic!("{:?}", fires[0].outcome) };
    // O título do PR é de terceiros: no pedido, só uma referência, e o texto cercado como dado não confiável.
    assert!(task.spec.prompt.starts_with("Revise acme/api#3: (título do PR acme/api#3, nos dados abaixo)"), "{}", task.spec.prompt);
    assert!(task.spec.prompt.contains("não confiável") && task.spec.prompt.ends_with("```text\ntítulo: PR 3\n```"), "{}", task.spec.prompt);
    assert_eq!(task.title.as_deref(), Some("Revisor: PR aberto acme/api#3"));
    assert_eq!(task.spec.autonomy, Autonomy::Edit, "por evento, nunca acima do teto do vínculo");
    assert_eq!(task.meta.get("bot.source").map(String::as_str), Some("pull_opened"));
    assert_eq!(task.meta.get("bot.pull").map(String::as_str), Some("https://github.com/acme/api/pull/3"));
    assert_eq!(task.client_ref.as_deref(), Some(format!("bot:{}:{}:3:{}", t.bot.id, t.bot.triggers[0].id, "c".repeat(12)).as_str()));
    assert!(task.spec.instructions.as_deref().unwrap().contains("Disparada por um PR aberto"));
    let Ok(FireOutcome::Request(request)) = &fires[1].outcome else { panic!("{:?}", fires[1].outcome) };
    assert_eq!((request.pull.number, request.title.as_str()), (3, "PR 3"));
    assert!(mgr.bot_watch_pulls(t.bot.id).await.unwrap().is_empty(), "o mesmo PR não dispara de novo");

    // Commit novo num PR visto: só `pull_updated`.
    open_pulls(&t.gh, &[(1, 'd'), (2, 'b'), (3, 'c')]);
    let fires = mgr.bot_watch_pulls(t.bot.id).await.unwrap();
    assert_eq!(fired(&fires), vec![(TriggerEvent::PullUpdated, TriggerAction::Run, 1)]);
    let Ok(FireOutcome::Task(updated)) = &fires[0].outcome else { panic!("{:?}", fires[0].outcome) };
    assert!(updated.spec.prompt.starts_with("Cumpra a missão descrita nas instruções para este PR."), "{}", updated.spec.prompt);
    assert_eq!(updated.title.as_deref(), Some("Revisor: commit novo no PR acme/api#1"));
    let events = mgr.docbot_events(t.bot.id, None, 50).unwrap();
    assert_eq!(events.iter().filter(|e| e.kind == BotEventKind::TriggerFired).count(), 3);

    // Reiniciar o daemon não dispara de novo o que já foi visto.
    let runs = mgr.bot_runs(t.bot.id, 10).unwrap();
    for run in &runs {
        wait_settled(&mgr, run.id).await;
    }
    drop(mgr);
    let mgr = Manager::with_binaries(Store::open(&t.db).unwrap(), HashMap::from([(AgentKind::ClaudeCode, t.bin.clone())])).unwrap();
    mgr.set_docbot_gh(Some(t.gh.program.clone()));
    assert!(mgr.bot_watch_pulls(t.bot.id).await.unwrap().is_empty());
    assert_eq!(mgr.bot_runs(t.bot.id, 10).unwrap().len(), runs.len());

    // Desligar esquece o que viu já ao salvar: religar antes da volta seguinte recomeça pela primeira volta.
    let edit = |enabled: bool, link_ids: Vec<Uuid>| BotInput {
        instructions: "Revise PRs.".into(),
        link_ids,
        triggers: t.bot.triggers.iter().map(|tr| BotTriggerInput { id: Some(tr.id), event: tr.event, enabled: Some(enabled), action: tr.action, prompt: tr.prompt.clone() }).collect(),
        ..BotInput { name: "Revisor".into(), ..BotInput::default() }
    };
    mgr.save_bot(Some(t.bot.id), edit(false, t.bot.link_ids.clone())).unwrap();
    open_pulls(&t.gh, &[(1, 'd'), (2, 'b'), (3, 'c'), (4, 'e')]);
    mgr.save_bot(Some(t.bot.id), edit(true, t.bot.link_ids.clone())).unwrap();
    assert!(mgr.bot_watch_pulls(t.bot.id).await.unwrap().is_empty(), "o PR 4 abriu com o gatilho desligado");
    open_pulls(&t.gh, &[(1, 'd'), (2, 'b'), (3, 'c'), (4, 'e'), (5, 'f')]);
    assert_eq!(fired(&mgr.bot_watch_pulls(t.bot.id).await.unwrap()).iter().map(|f| f.2).collect::<Vec<_>>(), vec![5, 5]);

    // Tirar o vínculo esquece o repositório: devolvido, recomeça pela primeira volta (não dispara pelo passado).
    mgr.save_bot(Some(t.bot.id), edit(true, Vec::new())).unwrap();
    assert!(mgr.bot_watch_pulls(t.bot.id).await.unwrap().is_empty());
    open_pulls(&t.gh, &[(1, 'd'), (2, 'b'), (3, 'c'), (4, 'e'), (5, 'f'), (6, '9')]);
    mgr.save_bot(Some(t.bot.id), edit(true, t.bot.link_ids.clone())).unwrap();
    assert!(mgr.bot_watch_pulls(t.bot.id).await.unwrap().is_empty(), "o PR 6 abriu sem o vínculo");
    open_pulls(&t.gh, &[(1, 'd'), (2, 'b'), (3, 'c'), (4, 'e'), (5, 'f'), (6, '9'), (7, '8')]);
    assert_eq!(fired(&mgr.bot_watch_pulls(t.bot.id).await.unwrap()).iter().map(|f| f.2).collect::<Vec<_>>(), vec![7, 7]);
    for run in mgr.bot_runs(t.bot.id, 20).unwrap() {
        wait_settled(&mgr, run.id).await;
    }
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

    // Sem vínculo nem teto: a agenda roda como o preset; o evento de PR, nunca acima de `edit`.
    save(Vec::new());
    assert_eq!(run(scheduled()), Autonomy::Full);
    assert_eq!(run(from_pull()), Autonomy::Edit);
    assert_eq!(run(BotRunInput { prompt: "Oi".into(), ..BotRunInput::default() }), Autonomy::Full, "o pedido manual é do usuário");
    // O vínculo mais restritivo vale.
    let strict = mgr.save_link(None, BotLinkInput { ceiling: Autonomy::ReadOnly, ..link(source.id, source.id) }).unwrap();
    save(vec![bot.links[0].id, strict.id]);
    assert_eq!(run(scheduled()), Autonomy::ReadOnly);
    // O teto do projeto onde roda também.
    save(vec![bot.links[0].id]);
    assert_eq!(run(scheduled()), Autonomy::Edit);
    mgr.set_terminal_delegation(source.id, Some(Autonomy::ReadOnly)).unwrap();
    assert_eq!(run(scheduled()), Autonomy::ReadOnly);
    let _ = docs;
    for id in ids {
        wait_settled(&mgr, id).await;
    }
}

#[tokio::test]
async fn gatilho_pausado_ou_com_gh_falhando_nao_dispara() {
    let (mgr, t) = triggered();
    // O `gh` falha: nada dispara nem fica registrado.
    t.gh.fail(LIST_OPEN, "gh: HTTP 502");
    assert!(mgr.bot_watch_pulls(t.bot.id).await.unwrap().is_empty());
    open_pulls(&t.gh, &[(1, 'a')]);
    assert!(mgr.bot_watch_pulls(t.bot.id).await.unwrap().is_empty(), "primeira volta de verdade");
    // Pausado: não lê o GitHub.
    let paused = BotInput {
        paused: Some(true),
        instructions: "Revise PRs.".into(),
        link_ids: t.bot.link_ids.clone(),
        triggers: t.bot.triggers.iter().map(|tr| BotTriggerInput { id: Some(tr.id), event: tr.event, enabled: Some(true), action: tr.action, prompt: tr.prompt.clone() }).collect(),
        ..BotInput { name: "Revisor".into(), ..BotInput::default() }
    };
    mgr.save_bot(Some(t.bot.id), paused).unwrap();
    let calls = t.gh.calls().len();
    open_pulls(&t.gh, &[(1, 'a'), (2, 'b')]);
    assert!(mgr.bot_watch_pulls(t.bot.id).await.unwrap().is_empty());
    assert_eq!(t.gh.calls().len(), calls);
}

#[test]
fn apagar_preset_ou_projeto_tira_a_referencia_dos_bots() {
    let Setup { mgr, bot, .. } = setup();
    let analyst = preset(&mgr, "Analista", Autonomy::ReadOnly);
    let own = preset(&mgr, "Do bot", Autonomy::Edit);
    let home_dir = folder();
    let home = project(&mgr, &home_dir, "casa");
    let link_ids = bot.link_ids.clone();
    let input = BotInput {
        name: bot.name.clone(),
        preset_id: Some(own.id),
        analyst_preset_id: Some(analyst.id),
        home_project: Some(home.id),
        link_ids,
        ..BotInput::default()
    };
    mgr.save_bot(Some(bot.id), input.clone()).unwrap();

    mgr.delete_preset(own.id).unwrap();
    mgr.remove_project(home.id).unwrap();
    let saved = mgr.bot(bot.id).unwrap();
    assert_eq!((saved.preset_id, saved.analyst_preset_id, saved.home_project), (None, Some(analyst.id), None));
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
    BotTriggerInput { id: None, event, enabled: None, action: TriggerAction::Run, prompt: prompt.into() }
}

#[test]
fn revisao_de_documentacao_so_vale_para_eventos_de_pr() {
    let Setup { mgr, bot, .. } = setup();
    for event in [TriggerEvent::TaskFailed, TriggerEvent::WorkItemAdded] {
        let docs = BotTriggerInput { action: TriggerAction::DocsReview, ..event_trigger(event, "") };
        let input = BotInput { triggers: vec![docs], link_ids: bot.link_ids.clone(), ..BotInput { name: bot.name.clone(), ..BotInput::default() } };
        assert!(is_invalid(mgr.save_bot(Some(bot.id), input)), "{event:?}");
    }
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

    // Falhou no destino de um vínculo: a execução roda ali, com os dados cercados e no máximo `edit`.
    let failed = failed_task(&docs.path);
    let fires = mgr.bot_task_failed(&failed).unwrap();
    assert_eq!(fires.len(), 1);
    let Ok(run) = &fires[0].outcome else { panic!("{:?}", fires[0].outcome) };
    assert_eq!((run.spec.cwd.as_str(), run.spec.autonomy), (docs.path.as_str(), Autonomy::Edit));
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

    let events = mgr.docbot_events(bot.id, None, 50).unwrap();
    assert_eq!(events.iter().filter(|e| e.kind == BotEventKind::TriggerFired).count(), 1);
    assert_eq!(mgr.bot_runs(bot.id, 10).unwrap().len(), 1);
    wait_settled(&mgr, run.id).await;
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
    let Ok(run) = &fires[0].outcome else { panic!("{:?}", fires[0].outcome) };
    assert_eq!((run.spec.cwd.as_str(), run.spec.autonomy), (docs.path.as_str(), Autonomy::Edit));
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
    let triggers = |enabled: bool| bot.triggers.iter().map(|t| BotTriggerInput { id: Some(t.id), enabled: Some(enabled), event: t.event, action: t.action, prompt: t.prompt.clone() }).collect();
    mgr.save_bot(Some(bot.id), BotInput { triggers: triggers(false), ..input.clone() }).unwrap();
    mgr.save_bot(Some(bot.id), BotInput { triggers: triggers(true), home_project: Some(source.id), ..input }).unwrap();
    let homed = [source.id, docs.id];
    assert!(mgr.bot_work_board(board, &homed, &[board_item("6", at(5))]).unwrap().is_empty(), "a primeira leitura de novo só registra");
    let fires = mgr.bot_work_board(board, &homed, &[board_item("6", at(5)), board_item("8", at(5))]).unwrap();
    let Ok(home_run) = &fires[0].outcome else { panic!("{:?}", fires[0].outcome) };
    assert_eq!((fires.len(), home_run.spec.cwd.as_str()), (1, source.path.as_str()));
    let events = mgr.docbot_events(bot.id, None, 50).unwrap();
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
    let events = mgr.docbot_events(bot.id, None, 50).unwrap();
    assert!(events.iter().any(|e| e.kind == BotEventKind::TriggerFailed && e.text.contains("teto de 2 execuções por hora")), "{events:?}");
    // O pedido direto não conta nem é barrado.
    let manual = mgr.bot_run(bot.id, BotRunInput { prompt: "Oi".into(), ..BotRunInput::default() }).unwrap();
    assert_eq!(mgr.bot_runs(bot.id, 10).unwrap().len(), 3);
    for run in mgr.bot_runs(bot.id, 10).unwrap() {
        wait_settled(&mgr, run.id).await;
    }
    let _ = manual;
}

#[tokio::test]
async fn pr_barrado_pelo_teto_nao_fica_lembrado_e_e_tentado_de_novo() {
    let (mgr, t) = triggered_with(av_core::Limits { bot_runs_per_hour: 1, ..av_core::Limits::default() });
    open_pulls(&t.gh, &[(1, 'a')]);
    assert!(mgr.bot_watch_pulls(t.bot.id).await.unwrap().is_empty());
    open_pulls(&t.gh, &[(1, 'a'), (2, 'b'), (3, 'c')]);
    let fires = mgr.bot_watch_pulls(t.bot.id).await.unwrap();
    let runs: Vec<(u32, bool)> =
        fires.iter().filter(|f| f.action == TriggerAction::Run && f.event == TriggerEvent::PullOpened).map(|f| (f.pull.number, f.outcome.is_ok())).collect();
    assert_eq!(runs, [(2, true), (3, false)], "o segundo passa do teto");
    // A volta seguinte tenta o PR 3 de novo (o 2 já ficou lembrado); a revisão de documentação não conta no teto.
    let again = mgr.bot_watch_pulls(t.bot.id).await.unwrap();
    assert_eq!(fired(&again), vec![(TriggerEvent::PullOpened, TriggerAction::Run, 3)]);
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
        "agent": "claude_code", "prompt": "oi", "cwd": api.path, "autonomy": "edit", "isolated": false
    }))
    .unwrap();
    let first = mgr.submit(spec).unwrap();
    wait_settled(&mgr, first.id).await;
    let second = mgr.retry(first.id).unwrap();
    wait_settled(&mgr, second.id).await;
    let second = mgr.get_task(second.id).unwrap();
    assert_eq!((second.status, second.retry_of), (av_core::TaskStatus::Failed, Some(first.id)));
    let fires = mgr.bot_task_failed(&second).unwrap();
    let Ok(run) = &fires[0].outcome else { panic!("{:?}", fires[0].outcome) };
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
        serde_json::from_value(serde_json::json!({ "agent": "claude_code", "prompt": "oi", "cwd": source.path, "autonomy": "edit", "isolated": false })).unwrap();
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
fn link_input_of(link: &av_core::docbot::BotLink) -> BotLinkInput {
    BotLinkInput {
        id: Some(link.id),
        name: link.name.clone(),
        from_project: link.from_project,
        to_project: link.to_project,
        role: link.role.clone(),
        read: link.read.clone(),
        surface: link.surface.clone(),
        edit: link.edit,
        ceiling: link.ceiling,
        publish: link.publish,
        instructions: link.instructions.clone(),
    }
}
