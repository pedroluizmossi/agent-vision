//! Pacote de configuração (`av_core::bundle`) com vínculos, bots e agendamentos (decisão 0034): referências
//! portáteis entre duas máquinas e nada importado começando a agir sozinho.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use av_core::bundle::{self, Bundle};
use av_core::bots::{BotInput, BotLinkInput, BotTriggerInput, LinkEdit, TriggerAction, TriggerEvent};
use av_core::schedules::{Recurrence, ScheduleInput, ScheduleTarget};
use av_core::{AgentKind, Autonomy, Avatar, Manager, PresetInput, Project, Store};
use uuid::Uuid;

fn manager() -> Manager {
    let dir = std::env::temp_dir().join(format!("av-test-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let bin = av_fake_cli::sh(&dir.join("claude"), "true");
    Manager::with_binaries(Store::in_memory().unwrap(), HashMap::from([(AgentKind::ClaudeCode, bin)])).unwrap()
}

/// Uma pasta nova e canônica no temporário: as duas "máquinas" cadastram a mesma.
fn folder() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("av-bundle-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    av_core::paths::canonicalize(&dir).unwrap()
}

fn project(mgr: &Manager, dir: &Path, name: &str) -> Project {
    mgr.add_project(dir.to_str().unwrap(), Some(name.into())).unwrap()
}

fn preset_input(name: &str) -> PresetInput {
    PresetInput {
        name: name.into(),
        description: String::new(),
        agent: AgentKind::ClaudeCode,
        model: None,
        effort: None,
        autonomy: Autonomy::Full,
        isolated: true,
        instructions: String::new(),
        delegates_to: Vec::new(),
        mcp_servers: Vec::new(),
        plugin_tools: Vec::new(),
        connections: Vec::new(),
        skills: Vec::new(),
        avatar: None,
    }
}

/// A máquina de origem: projetos `api` e `docs`, o preset Guardião, um vínculo, um bot com gatilho ligado e dois
/// agendamentos ligados (do bot e de uma tarefa comum).
struct Source {
    mgr: Manager,
    api: PathBuf,
    docs: PathBuf,
}

fn source() -> Source {
    let mgr = manager();
    let (api, docs) = (folder(), folder());
    let (a, d) = (project(&mgr, &api, "api"), project(&mgr, &docs, "docs"));
    let revisor = mgr.create_preset(preset_input("Guardião")).unwrap();
    let link = mgr
        .save_link(None, BotLinkInput {
            id: None,
            name: "API para o portal".into(),
            from_project: a.id,
            to_project: d.id,
            role: "portal".into(),
            read: vec!["content/**/*.md".into()],
            edit: LinkEdit::Propose,
            ceiling: Autonomy::Full,
            instructions: "Só o guia.".into(),
        })
        .unwrap();
    let bot = mgr
        .save_bot(None, BotInput {
            name: "Revisor de PR".into(),
            description: "Revisa cada PR.".into(),
            avatar: Some(Avatar::Art { id: "coruja".into() }),
            preset_id: Some(revisor.id),
            instructions: "Revise o PR com cuidado.".into(),
            home_project: Some(a.id),
            triggers: vec![BotTriggerInput {
                id: None,
                event: TriggerEvent::PullOpened,
                enabled: Some(true),
                action: TriggerAction::Run,
                prompt: "Revise {{pull.url}}".into(),
                source: None,
                workflow: None,
            }],
            link_ids: vec![link.id],
            ..BotInput::default()
        })
        .unwrap();
    let daily = Recurrence::Daily { time: "09:00".into(), weekdays: vec![1] };
    mgr.save_schedule(None, ScheduleInput {
        name: "Revisão de segunda".into(),
        enabled: Some(true),
        recurrence: daily.clone(),
        target: ScheduleTarget::Bot { bot_id: bot.id, prompt: "Resuma a semana".into() },
        catch_up: Some(true),
        skip_if_running: None,
    })
    .unwrap();
    mgr.save_schedule(None, ScheduleInput {
        name: "Testes do portal".into(),
        enabled: Some(true),
        recurrence: daily,
        target: ScheduleTarget::Task { project_id: d.id, preset_id: Some(revisor.id), prompt: "Rode os testes".into() },
        catch_up: None,
        skip_if_running: None,
    })
    .unwrap();
    Source { mgr, api, docs }
}

/// O pacote pelo JSON, como o arquivo baixado.
fn through_json(bundle: &Bundle) -> (String, Bundle) {
    let json = serde_json::to_string(bundle).unwrap();
    (json.clone(), serde_json::from_str(&json).unwrap())
}

#[test]
fn bundle_leva_vinculos_bots_e_agendamentos_e_o_importado_chega_desligado() {
    let Source { mgr: origin, api, docs } = source();
    let (json, bundle) = through_json(&bundle::export(&origin).unwrap());
    // Nada de id da máquina de origem no arquivo: projeto pela pasta, preset e bot pelo nome, vínculo pela chave.
    for link in origin.links().unwrap() {
        assert!(!json.contains(&link.link.id.to_string()), "id do vínculo vazou");
        assert!(!json.contains(&link.link.from_project.to_string()), "id do projeto vazou");
    }
    for bot in origin.bots().unwrap() {
        assert!(!json.contains(&bot.id.to_string()), "id do bot vazou");
    }
    assert_eq!(bundle.bots[0].links, vec!["API para o portal".to_owned()]);

    // Outra máquina com os projetos nas mesmas pastas.
    let target = manager();
    let (a, d) = (project(&target, &api, "api"), project(&target, &docs, "docs"));
    let report = bundle::import(&target, bundle.clone()).unwrap();
    assert_eq!((report.links_created, report.bots_created, report.schedules_created), (1, 1, 2), "{:?}", report.warnings);
    let link = &target.links().unwrap()[0].link;
    assert_eq!((link.from_project, link.to_project, link.name.as_str()), (a.id, d.id, "API para o portal"));
    assert_eq!((link.read.clone()), (vec!["content/**/*.md".to_owned()]));
    let bot = &target.bots().unwrap()[0];
    let revisor = target.presets().unwrap().into_iter().find(|p| p.name == "Guardião").unwrap();
    assert_eq!((bot.preset_id, bot.home_project, bot.link_ids.clone()), (Some(revisor.id), Some(a.id), vec![link.id]));
    assert_eq!((bot.avatar.clone()), (Some(Avatar::Art { id: "coruja".into() })));
    // O gatilho e os agendamentos chegam desligados, com aviso.
    assert_eq!(bot.triggers.len(), 1);
    assert!(!bot.triggers[0].enabled);
    assert_eq!(bot.triggers[0].prompt, "Revise {{pull.url}}");
    let schedules = target.schedules().unwrap();
    assert!(schedules.iter().all(|s| !s.enabled && s.next_run.is_none()));
    let weekly = schedules.iter().find(|s| s.name == "Revisão de segunda").unwrap();
    assert_eq!(weekly.target, ScheduleTarget::Bot { bot_id: bot.id, prompt: "Resuma a semana".into() });
    assert!(weekly.catch_up);
    let tests = schedules.iter().find(|s| s.name == "Testes do portal").unwrap();
    assert_eq!(tests.target, ScheduleTarget::Task {
        project_id: d.id,
        preset_id: Some(revisor.id),
        prompt: "Rode os testes".into()
    });
    assert!(report.warnings.iter().any(|w| w.contains("gatilhos de PR chegaram desligados")), "{:?}", report.warnings);
    assert_eq!(report.warnings.iter().filter(|w| w.contains("chegou desligado")).count(), 2);

    // Aqui o usuário liga o gatilho e um agendamento; importar de novo atualiza, mantém os ids e o que ele ligou.
    let trigger = bot.triggers[0].clone();
    target
        .save_bot(Some(bot.id), BotInput {
            name: bot.name.clone(),
            preset_id: bot.preset_id,
            home_project: bot.home_project,
            link_ids: bot.link_ids.clone(),
            triggers: vec![BotTriggerInput {
                id: Some(trigger.id),
                event: trigger.event,
                enabled: Some(true),
                action: trigger.action,
                prompt: trigger.prompt.clone(),
                source: None,
                workflow: None,
            }],
            ..BotInput::default()
        })
        .unwrap();
    target
        .save_schedule(Some(weekly.id), ScheduleInput {
            name: weekly.name.clone(),
            enabled: Some(true),
            recurrence: weekly.recurrence.clone(),
            target: weekly.target.clone(),
            catch_up: None,
            skip_if_running: None,
        })
        .unwrap();
    // Com o gatilho ligado e sem pausa, o bot daqui está ativo: o arquivo não mexe nele.
    let again = bundle::import(&target, bundle.clone()).unwrap();
    assert_eq!((again.links_updated, again.bots_updated, again.schedules_updated), (1, 0, 2), "{:?}", again.warnings);
    assert_eq!((again.links_created, again.bots_created, again.schedules_created), (0, 0, 0));
    assert!(
        again.warnings.iter().any(|w| w == "o bot Revisor de PR está ativo aqui; desligue os gatilhos ou pause para importar por cima"),
        "{:?}",
        again.warnings
    );
    let active = &target.bots().unwrap()[0];
    assert_eq!((active.description.as_str(), active.instructions.as_str()), ("", ""), "o bot ativo ficou como estava");

    // Pausado, ele é atualizado: mantém o id, o vínculo, o gatilho (ligado) e o pausado daqui.
    let paused = BotInput {
        name: active.name.clone(),
        preset_id: active.preset_id,
        home_project: active.home_project,
        link_ids: active.link_ids.clone(),
        triggers: vec![BotTriggerInput {
            id: Some(trigger.id),
            event: trigger.event,
            enabled: Some(true),
            action: trigger.action,
            prompt: trigger.prompt.clone(),
            source: None,
            workflow: None,
        }],
        paused: Some(true),
        ..BotInput::default()
    };
    target.save_bot(Some(bot.id), paused).unwrap();
    let again = bundle::import(&target, bundle).unwrap();
    assert_eq!((again.links_updated, again.bots_updated, again.schedules_updated), (1, 1, 2), "{:?}", again.warnings);
    assert!(!again.warnings.iter().any(|w| w.contains("desligad") || w.contains("ativo")), "{:?}", again.warnings);
    let bots = target.bots().unwrap();
    assert_eq!(bots.len(), 1);
    assert_eq!((bots[0].id, bots[0].link_ids.clone(), bots[0].paused), (bot.id, vec![link.id], true));
    assert_eq!(bots[0].triggers[0].id, trigger.id);
    assert!(bots[0].triggers[0].enabled, "o gatilho ligado aqui continua ligado");
    // A descrição e a missão voltaram às do arquivo.
    assert_eq!((bots[0].description.as_str(), bots[0].instructions.as_str()), ("Revisa cada PR.", "Revise o PR com cuidado."));
    assert_eq!(target.links().unwrap().len(), 1);
    let schedules = target.schedules().unwrap();
    assert_eq!(schedules.len(), 2);
    assert!(schedules.iter().find(|s| s.id == weekly.id).unwrap().enabled);
    assert!(!schedules.iter().find(|s| s.id == tests.id).unwrap().enabled);
}

/// Um vínculo `api → docs` daqui, mais restrito que o do arquivo.
fn strict_link(mgr: &Manager, from: Uuid, to: Uuid, name: &str, edit: LinkEdit) -> av_core::bots::BotLink {
    mgr.save_link(None, BotLinkInput {
        id: None,
        name: name.into(),
        from_project: from,
        to_project: to,
        role: String::new(),
        read: Vec::new(),
        edit,
        ceiling: Autonomy::ReadOnly,
        instructions: String::new(),
    })
    .unwrap()
}

#[test]
fn bundle_nao_amplia_vinculo_daqui_e_sem_nome_so_casa_se_for_igual() {
    let Source { mgr: origin, api, docs } = source();
    let mut bundle = bundle::export(&origin).unwrap();
    // No arquivo: edição permitida, teto edit.
    bundle.links[0].edit = LinkEdit::Allowed;
    let target = manager();
    let (a, d) = (project(&target, &api, "api"), project(&target, &docs, "docs"));
    let named = strict_link(&target, a.id, d.id, "API para o portal", LinkEdit::Off);
    let unnamed = strict_link(&target, a.id, d.id, "", LinkEdit::Off);

    // Com o mesmo nome, atualiza sem subir edição nem teto, e avisa.
    let report = bundle::import(&target, bundle.clone()).unwrap();
    assert_eq!((report.links_updated, report.links_created), (1, 0), "{:?}", report.warnings);
    let has = |text: &str| report.warnings.iter().any(|w| w.contains(text));
    assert!(has("a edição ficou a daqui") && has("o teto de autonomia ficou o daqui"));
    let link = target.link(named.id).unwrap();
    assert_eq!((link.edit, link.ceiling), (LinkEdit::Off, Autonomy::ReadOnly));
    assert_eq!(link.instructions, "Só o guia.", "o resto vem do arquivo");

    // Descer pode: o daqui `allowed` vira o `propose` do arquivo, sem aviso de edição.
    let mut lower = bundle.clone();
    lower.links[0].edit = LinkEdit::Propose;
    target
        .save_link(Some(named.id), BotLinkInput {
            id: None,
            name: named.name.clone(),
            from_project: a.id,
            to_project: d.id,
            role: String::new(),
            read: Vec::new(),
            edit: LinkEdit::Allowed,
            ceiling: Autonomy::Full,
            instructions: String::new(),
        })
        .unwrap();
    let report = bundle::import(&target, lower).unwrap();
    assert!(!report.warnings.iter().any(|w| w.contains("a edição ficou")), "{:?}", report.warnings);
    assert_eq!(target.link(named.id).unwrap().edit, LinkEdit::Propose);

    // Sem nome e diferente: não mexe no daqui (que pode estar em uso), cria outro.
    let mut nameless = bundle;
    nameless.links[0].name = String::new();
    nameless.bots.clear();
    nameless.schedules.clear();
    let report = bundle::import(&target, nameless.clone()).unwrap();
    assert_eq!((report.links_updated, report.links_created), (0, 1), "{:?}", report.warnings);
    assert_eq!(target.link(unnamed.id).unwrap(), unnamed);
    // Sem nome e igual em tudo: é o mesmo vínculo.
    let report = bundle::import(&target, nameless).unwrap();
    assert_eq!((report.links_updated, report.links_created), (1, 0), "{:?}", report.warnings);
    assert_eq!(target.links().unwrap().len(), 3);
}

#[test]
fn bundle_sem_o_projeto_ou_o_preset_daqui_avisa_e_importa_o_resto() {
    let Source { mgr: origin, api, docs: _ } = source();
    let mut bundle = bundle::export(&origin).unwrap();
    // O preset Guardião não vem no arquivo e não existe aqui; o projeto docs também não.
    bundle.presets.retain(|p| p.input.name != "Guardião");
    let target = manager();
    let a = project(&target, &api, "api");
    let report = bundle::import(&target, bundle).unwrap();
    assert_eq!((report.links_created, report.bots_created, report.schedules_created), (0, 1, 1), "{:?}", report.warnings);
    let has = |text: &str| report.warnings.iter().any(|w| w.contains(text));
    assert!(has("vínculo API para o portal: o projeto"), "{:?}", report.warnings);
    assert!(has("bot Revisor de PR: o vínculo API para o portal não foi importado"), "{:?}", report.warnings);
    assert!(has("bot Revisor de PR: preset Guardião desconhecido"), "{:?}", report.warnings);
    assert!(has("agendamento Testes do portal: o projeto"), "{:?}", report.warnings);
    let bot = &target.bots().unwrap()[0];
    assert_eq!((bot.preset_id, bot.home_project, bot.link_ids.len()), (None, Some(a.id), 0));
    assert!(target.links().unwrap().is_empty());
    let schedules = target.schedules().unwrap();
    assert_eq!(schedules.len(), 1);
    assert_eq!(schedules[0].target, ScheduleTarget::Bot { bot_id: bot.id, prompt: "Resuma a semana".into() });
    assert!(!schedules[0].enabled);
}

#[test]
fn bundle_com_imagem_enviada_que_nao_existe_aqui_fica_sem_avatar() {
    let Source { mgr: origin, api, docs } = source();
    let mut bundle = bundle::export(&origin).unwrap();
    bundle.bots[0].avatar = Some(Avatar::Image { id: Uuid::new_v4() });
    let target = manager();
    project(&target, &api, "api");
    project(&target, &docs, "docs");
    bundle::import(&target, bundle).unwrap();
    assert_eq!(target.bots().unwrap()[0].avatar, None);
}

#[test]
fn bundle_antigo_sem_bots_vinculos_e_agendamentos_continua_importando() {
    let old: Bundle = serde_json::from_str(r#"{"version":1,"presets":[],"templates":[]}"#).unwrap();
    assert!(old.links.is_empty() && old.bots.is_empty() && old.schedules.is_empty());
    let target = manager();
    let report = bundle::import(&target, old).unwrap();
    assert_eq!((report.links_created, report.bots_created, report.schedules_created), (0, 0, 0));
    assert!(target.bots().unwrap().is_empty());
    // E o pacote sem nada disso não leva as chaves novas.
    let json = serde_json::to_string(&Bundle::empty()).unwrap();
    assert!(!json.contains("\"bots\"") && !json.contains("\"links\"") && !json.contains("\"schedules\""));
}

#[test]
fn item_que_esta_versao_recusa_vira_aviso_e_o_resto_do_pacote_entra() {
    let target = manager();
    let here = folder();
    let api = project(&target, &here, "api");
    let kept = target.create_preset(preset_input("Fica")).unwrap();
    let mut bundle = Bundle::empty();
    let preset = |name: &str, effort: Option<&str>| bundle::BundlePreset {
        input: PresetInput { effort: effort.map(Into::into), ..preset_input(name) },
        delegates_to_names: vec!["Bom".into()],
    };
    bundle.presets = vec![preset(&"x".repeat(41), None), preset("Fica", Some("muito alto")), preset("Bom", None)];
    bundle.presets[2].delegates_to_names.clear();
    bundle.projects = vec![serde_json::from_value(serde_json::json!({ "path": api.path, "instructions": "x".repeat(20_001) })).unwrap()];
    bundle.favorite_prompts = vec!["revise o PR".into()];
    let report = bundle::import(&target, bundle).unwrap();
    assert_eq!((report.presets_created, report.presets_updated, report.projects_updated, report.favorites_added), (1, 0, 0, 1));
    assert_eq!(report.warnings.len(), 3, "{:?}", report.warnings);
    let after = target.presets().unwrap();
    assert!(after.iter().any(|p| p.name == "Bom"));
    assert!(after.iter().find(|p| p.id == kept.id).unwrap().delegates_to.is_empty(), "o recusado não muda pela metade");
}

#[test]
fn bot_com_acento_em_outra_caixa_e_o_mesmo_bot() {
    let target = manager();
    let bot = |name: &str| bundle::BundleBot {
        name: name.into(), description: String::new(), avatar: None, preset: None, instructions: "Cuide.".into(), home_project: None,
        paused: true, links: Vec::new(), triggers: Vec::new(),
    };
    let mut bundle = Bundle::empty();
    bundle.bots = vec![bot("Revisão")];
    assert_eq!(bundle::import(&target, bundle.clone()).unwrap().bots_created, 1);
    bundle.bots = vec![bot("REVISÃO")];
    let report = bundle::import(&target, bundle).unwrap();
    assert_eq!((report.bots_updated, report.warnings.len()), (1, 0), "{:?}", report.warnings);
}

#[test]
fn bundle_antigo_com_modelos_de_tarefa_importa_o_resto_e_avisa() {
    // Um arquivo da 0.42: o primeiro modelo é o que ela exportava; o segundo está incompleto e não derruba a importação.
    let old: Bundle = serde_json::from_str(
        r#"{"version":1,"presets":[{"name":"Meu testador","agent":"claude_code","delegates_to_names":[]}],"templates":[
            {"name":"Rodar testes","agent":"codex","prompt":"rode {{pasta}}","project_path":"/x","preset":"Meu testador","role":null,
             "model":null,"effort":null,"autonomy":"read_only","isolated":false},
            {"name":"Só o nome"}
        ],"favorite_prompts":["revise o PR"]}"#,
    )
    .unwrap();
    let target = manager();
    let report = bundle::import(&target, old).unwrap();
    assert_eq!((report.presets_created, report.favorites_added), (1, 1));
    assert!(target.presets().unwrap().iter().any(|p| p.name == "Meu testador"));
    assert_eq!(report.warnings.len(), 1, "{:?}", report.warnings);
    assert!(report.warnings[0].contains("2 modelo(s) de tarefa") && report.warnings[0].contains("não existem mais"), "{:?}", report.warnings);
}

#[test]
fn bundle_com_gatilho_de_acao_removida_importa_o_resto_e_avisa() {
    // Um arquivo da 0.21 com o bot de documentação: a ação `docs_review` não existe mais.
    let old: Bundle = serde_json::from_str(
        r#"{"version":1,"presets":[],"templates":[],"bots":[{"name":"Docs","kind":"docs","triggers":[
            {"event":"pull_opened","action":"docs_review","enabled":true},
            {"event":"pull_updated","action":"run","enabled":true,"prompt":"Revise"}
        ]}]}"#,
    )
    .unwrap();
    let target = manager();
    let report = bundle::import(&target, old).unwrap();
    assert_eq!(report.bots_created, 1);
    assert!(report.warnings.iter().any(|w| w.contains("1 gatilho(s)")), "{:?}", report.warnings);
    let triggers = &target.bots().unwrap()[0].triggers;
    assert_eq!(triggers.len(), 1);
    assert_eq!((triggers[0].event, triggers[0].action, triggers[0].prompt.as_str()), (TriggerEvent::PullUpdated, TriggerAction::Run, "Revise"));
}

#[test]
fn cofre_importar_nao_autoriza_o_destino() {
    let mgr = manager();
    let mut pacote = bundle::export(&mgr).unwrap();
    pacote.connections.push(serde_json::from_value(serde_json::json!({
        "name": "jira",
        "transport": {"kind":"http", "url":"https://jira.example.com/mcp"},
        "credential": {"source":{"from":"vault","name":"jira"}, "target":{"to":"bearer"}}
    })).unwrap());
    let report = bundle::import(&mgr, pacote).unwrap();
    assert_eq!(report.connections_created, 1);
    let connection = mgr.connections().unwrap().pop().unwrap();
    assert!(!connection.enabled && connection.credential.is_none());
}

#[test]
fn bundle_acha_o_bot_daqui_com_acento_em_outra_caixa() {
    let target = manager();
    let bot = |name: &str| serde_json::json!({ "version": 1, "bots": [{ "name": name, "instructions": "Leia o PR." }] });
    bundle::import(&target, serde_json::from_value(bot("Revisão de PR")).unwrap()).unwrap();
    let report = bundle::import(&target, serde_json::from_value(bot("REVISÃO DE PR")).unwrap()).unwrap();
    assert_eq!((report.bots_updated, report.bots_created, report.warnings), (1, 0, Vec::<String>::new()));
    assert_eq!(target.bots().unwrap().len(), 1);
}

#[test]
fn preset_que_delega_para_si_mesmo_vira_aviso_e_a_importacao_segue() {
    let target = manager();
    let mut bundle = Bundle::empty();
    let preset = |name: &str, to: &[&str]| bundle::BundlePreset {
        input: preset_input(name),
        delegates_to_names: to.iter().map(|s| (*s).to_owned()).collect(),
    };
    bundle.presets = vec![preset("Sozinho", &["Sozinho", "Outro"]), preset("Outro", &[])];
    bundle.favorite_prompts = vec!["revise o PR".into()];
    let report = bundle::import(&target, bundle).expect("a delegação inválida vira aviso");
    assert_eq!((report.presets_created, report.favorites_added), (2, 1));
    assert!(report.warnings.iter().any(|w| w.contains("Sozinho")), "{:?}", report.warnings);
    let all = target.presets().unwrap();
    let by = |name: &str| all.iter().find(|p| p.name == name).unwrap().clone();
    assert_eq!(by("Sozinho").delegates_to, vec![by("Outro").id], "a delegação que vale fica");
}

#[test]
fn projeto_com_conexao_ou_skill_de_nome_invalido_vira_aviso_e_a_importacao_segue() {
    let target = manager();
    let here = folder();
    project(&target, &here, "api");
    let mut bundle = Bundle::empty();
    bundle.projects = vec![serde_json::from_value(serde_json::json!({
        "path": here, "instructions": "Leia o AGENTS.md.", "connections": ["docs"], "skills": ["Nome Ruim"]
    }))
    .unwrap()];
    bundle.favorite_prompts = vec!["revise o PR".into()];
    let report = bundle::import(&target, bundle).expect("o nome inválido vira aviso");
    assert_eq!((report.projects_updated, report.favorites_added), (1, 1));
    assert!(report.warnings.iter().any(|w| w.contains("Nome Ruim")), "{:?}", report.warnings);
    let after = target.projects().unwrap().remove(0);
    assert_eq!((after.instructions.as_str(), after.connections), ("Leia o AGENTS.md.", vec!["docs".to_owned()]));
}

#[test]
fn preset_com_servidor_mcp_antigo_invalido_vira_aviso_e_a_importacao_segue() {
    let target = manager();
    let mut bundle = Bundle::empty();
    let broken = av_core::model::McpServerRef { name: "docs".into(), url: "http://exemplo.com/mcp".into(), token_env: None };
    bundle.presets = vec![
        bundle::BundlePreset { input: PresetInput { mcp_servers: vec![broken], ..preset_input("Antigo") }, delegates_to_names: Vec::new() },
        bundle::BundlePreset { input: preset_input("Bom"), delegates_to_names: Vec::new() },
    ];
    let report = bundle::import(&target, bundle).expect("o servidor inválido vira aviso");
    assert_eq!(report.presets_created, 2);
    assert_eq!(report.warnings.len(), 1, "{:?}", report.warnings);
}

#[test]
fn reimportar_onde_a_conexao_ja_usa_o_cofre_nao_avisa_nada() {
    let mgr = manager();
    mgr.save_connection(None, serde_json::from_value(serde_json::json!({
        "name": "jira",
        "transport": {"kind":"http", "url":"https://jira.example.com/mcp"},
        "credential": {"source":{"from":"vault","name":"jira"}, "target":{"to":"bearer"}}
    })).unwrap()).unwrap();
    let report = bundle::import(&mgr, bundle::export(&mgr).unwrap()).unwrap();
    assert_eq!((report.connections_created, report.warnings), (0, Vec::<String>::new()));
    assert!(mgr.connections().unwrap()[0].credential.is_some());
}
