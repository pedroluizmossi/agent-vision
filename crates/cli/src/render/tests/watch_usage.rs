use crate::render::*;
use av_core::{EventKind, TaskEvent};

use crate::render::events::permission_decision;
use av_core::{AgentKind, Project, TaskTemplate, TemplateInput, UsageRow};
use std::collections::HashMap;

fn task(n: u128, parent: Option<u128>, status: TaskStatus, prompt: &str, minutes_ago: i64) -> Task {
    let mut t: Task = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(n), "agent": "claude_code", "prompt": prompt, "cwd": "/p",
        "status": status, "created_at": Utc::now(), "started_at": null, "finished_at": null,
        "exit_code": null, "session_id": null, "cost_usd": null, "summary": null, "retry_of": null
    }))
    .unwrap();
    t.created_at = Utc::now() - chrono::Duration::minutes(minutes_ago);
    t.parent_id = parent.map(Uuid::from_u128);
    t
}

fn project(n: u128, name: &str, path: &str) -> Project {
    Project { id: Uuid::from_u128(n), name: name.into(), path: path.into(), created_at: Utc::now(), instructions: String::new(), defaults: Default::default(), paused: false, connections: Vec::new(), skills: Vec::new(), check: None, check_command: None, origin: None }
}

fn row(agent: AgentKind, model: Option<&str>, cwd: &str, tasks: u64, failed: u64, cost: f64, secs: f64) -> UsageRow {
    UsageRow {
        day: "2026-11-24".into(),
        agent: Some(agent),
        model: model.map(Into::into),
        cwd: cwd.into(),
        tasks,
        failed,
        cancelled: 0,
        cost_usd: cost,
        duration_s: secs,
        tokens_in: 0,
        tokens_out: 0,
        api_equivalent_usd: 0.0,
        estimated_usd: 0.0,
        source: Default::default(),
        unpriced_tokens: 0,
        provider: None,
        project: None,
        subjects: None,
    }
}

#[test]
fn uso_conta_uma_vez_a_tarefa_que_aparece_em_duas_linhas() {
    let ids = |list: &[&str]| list.iter().map(|id| (*id).to_owned()).collect::<Vec<_>>();
    let of = |model, day: &str, counted: &[&str], failed: &[&str]| UsageRow {
        day: day.into(),
        subjects: Some(av_core::UsageSubjects { counted: ids(counted), failed: ids(failed) }),
        ..row(AgentKind::ClaudeCode, Some(model), "/p", counted.len() as u64, failed.len() as u64, 1.0, 10.0)
    };
    // Uma tarefa que falhou com dois modelos, num deles em dois dias, e outra que só usou o segundo.
    let rows = [of("opus", "2026-11-24", &["a"], &["a"]), of("haiku", "2026-11-24", &["a", "b"], &["a"]), of("haiku", "2026-11-25", &["a"], &["a"])];
    let by_model = usage_groups(&rows, UsageBy::Model, &[]);
    let counts = |g: &UsageGroup| (g.tasks, g.failed);
    assert_eq!(by_model.iter().map(|g| (g.name.as_str(), counts(g))).collect::<Vec<_>>(), [("haiku", (2, 1)), ("opus", (1, 1))]);
    let total = usage_total(&by_model);
    assert_eq!((counts(&total), total.cost_usd, total.duration_s), ((2, 1), 3.0, 30.0));
    assert_eq!(counts(&usage_groups(&rows, UsageBy::Agent, &[])[0]), (2, 1));
}

#[test]
fn watch_mostra_ativas_ou_recentes() {
    let tasks = [
        task(1, None, TaskStatus::Completed, "a", 1),
        task(2, None, TaskStatus::Running, "b", 2),
        task(3, None, TaskStatus::Queued, "c", 3),
    ];
    let ids = |v: Vec<&Task>| v.iter().map(|t| t.id.as_u128()).collect::<Vec<_>>();
    assert_eq!(ids(watch_select(&tasks, false, 10)), [2, 3]);
    assert_eq!(ids(watch_select(&tasks, true, 2)), [1, 2]);
}

#[test]
fn quadro_do_watch_poe_subtarefas_sob_o_pai_com_atividade() {
    let now = Utc::now();
    let mut pai = task(1, None, TaskStatus::Running, "tarefa pai", 5);
    pai.started_at = Some(now - chrono::Duration::seconds(65));
    pai.cost_usd = Some(0.5);
    let mut filha = task(2, Some(1), TaskStatus::Running, "subtarefa", 1);
    filha.cost_usd = Some(0.25);
    let outra = task(3, None, TaskStatus::Queued, "outra", 0);
    // A mais recente vem primeiro, mas a filha fica embaixo do pai.
    let list = [&outra, &filha, &pai];
    let activity = HashMap::from([(pai.id, "→ Bash cargo test".to_string())]);
    let text = watch_frame(&list, &list, &activity, false, now, false);
    let lines: Vec<&str> = text.lines().collect();
    assert!(lines[0].starts_with("av watch · 3 tarefa(s) ativa(s) · US$ 0.7500"), "{}", lines[0]);
    assert!(lines[2].starts_with("ID        STATUS"), "{}", lines[2]);
    assert!(lines[3].contains("na fila") && lines[3].ends_with("outra"), "{}", lines[3]);
    assert!(lines[4].contains("rodando") && lines[4].contains("1m05s"), "{}", lines[4]);
    assert!(lines[4].contains("US$ 0.5000  → Bash cargo test") && lines[4].ends_with("tarefa pai"), "{}", lines[4]);
    assert!(lines[5].ends_with("↳ subtarefa"), "{}", lines[5]);
    assert!(!text.contains('\x1b'));
    assert_eq!(strip(&watch_frame(&list, &list, &activity, false, now, true)), text);
    // O limite corta a tabela, e não a conta do cabeçalho.
    let cut = watch_frame(&list[..1], &list, &activity, false, now, false);
    assert!(cut.starts_with("av watch · 3 tarefa(s) ativa(s), mostrando 1 · US$ 0.7500"), "{cut}");
}

#[test]
fn quadro_do_watch_vazio_explica_o_a() {
    let text = watch_frame(&[], &[], &HashMap::new(), false, Utc::now(), false);
    assert!(text.ends_with("nenhuma tarefa ativa (use -a para ver as recentes)\n"), "{text}");
}

#[test]
fn atividade_vem_de_ferramenta_ou_mensagem() {
    let tool: EventKind = serde_json::from_value(serde_json::json!({
        "type": "tool_call", "name": "Read", "input": { "file_path": "src/a.rs" }
    }))
    .unwrap();
    assert_eq!(activity(&tool).as_deref(), Some("→ Read src/a.rs"));
    assert_eq!(activity(&EventKind::Message { text: "feito\n\nok".into() }).as_deref(), Some("feito ok"));
    assert_eq!(activity(&EventKind::Status { status: TaskStatus::Running, cancelled_by: None }), None);
}

#[test]
fn pedido_de_permissao_aberto_aparece_ate_a_decisao() {
    let ev = |seq: u64, kind: serde_json::Value| TaskEvent {
        task_id: Uuid::nil(), seq, ts: Utc::now(), kind: serde_json::from_value(kind).unwrap(),
    };
    let ask = |id: &str, command: &str| {
        serde_json::json!({ "type": "permission_request", "request_id": id, "tool": "Bash", "input": { "command": command } })
    };
    let events = vec![
        ev(1, ask("a", "npm test")),
        ev(2, ask("b", "rm -rf build")),
        ev(3, serde_json::json!({ "type": "permission_decision", "request_id": "a", "allow": true, "by": "user" })),
    ];
    assert_eq!(open_permissions(&events), ["Bash rm -rf build"]);
    assert_eq!(activity(&events[0].kind).as_deref(), Some("? pede permissão: Bash npm test"));
    assert_eq!(activity(&events[2].kind).as_deref(), Some("permissão: permitido por você"));
    let none = Default::default();
    assert_eq!(permission_decision(false, av_core::PermissionBy::Timeout, Some("sem resposta do usuário"), &none), "permissão: negado: sem resposta no prazo");
    assert_eq!(permission_decision(false, av_core::PermissionBy::User, Some("não"), &none), "permissão: negado por você (não)");
    // A resposta a uma pergunta do agent mostra a escolha.
    let answers = [("Chá ou café?".to_owned(), "Café".to_owned())].into();
    assert_eq!(permission_decision(true, av_core::PermissionBy::User, None, &answers), "respondido por você: Chá ou café? → Café");
    assert_eq!(waiting_text(av_core::WaitReason::Permission), "você aprovar ou negar uma ferramenta (responda no app)");
}

#[test]
fn tela_redesenha_no_lugar() {
    assert_eq!(screen("a\nb\n"), "\x1b[Ha\x1b[K\x1b[2;1Hb\x1b[K\x1b[J");
}

#[test]
fn linha_de_status_sem_terminal() {
    let mut t = task(0xabcdef12 << 96, Some(1), TaskStatus::Failed, "quebrou\ntudo", 0);
    t.cost_usd = Some(0.1);
    let line = watch_status_line(&t, Utc::now());
    assert!(line.contains(&format!(" abcdef12 {:<21} Claude Code ", "falhou")) && line.ends_with("US$ 0.1000 ↳ quebrou tudo"), "{line}");
}

#[test]
fn projeto_mais_especifico_ganha() {
    let projects = [project(1, "mono", "/w/mono"), project(2, "web", "/w/mono/web"), project(3, "x", "/w/monolito")];
    let id = |path| project_for(path, &projects).map(|p| p.id.as_u128());
    assert_eq!(id("/w/mono/web/src"), Some(2));
    assert_eq!(id("/w/mono/api"), Some(1));
    assert_eq!(id("/w/mono"), Some(1));
    assert_eq!(id("/w/outro"), None);
}

#[test]
fn uso_agrupa_por_projeto_agent_e_modelo() {
    let projects = [project(1, "mono", "/w/mono"), project(2, "web", "/w/mono/web")];
    let rows = [
        row(AgentKind::ClaudeCode, Some("opus"), "/w/mono/web", 2, 1, 1.0, 60.0),
        row(AgentKind::Codex, None, "/w/mono", 1, 0, 0.5, 30.0),
        row(AgentKind::ClaudeCode, Some("opus"), "/w/mono/web/app", 1, 0, 0.25, 30.0),
        row(AgentKind::ClaudeCode, None, "/tmp", 3, 0, 0.0, 0.0),
    ];
    let names = |by| {
        usage_groups(&rows, by, &projects).into_iter().map(|g| (g.name, g.tasks)).collect::<Vec<(String, u64)>>()
    };
    let pairs = |v: &[(&str, u64)]| v.iter().map(|(n, t)| (n.to_string(), *t)).collect::<Vec<_>>();
    assert_eq!(names(UsageBy::Project), pairs(&[("web", 3), ("mono", 1), ("(fora de projetos)", 3)]));
    assert_eq!(names(UsageBy::Agent), pairs(&[("Claude Code", 6), ("Codex", 1)]));
    assert_eq!(
        names(UsageBy::Model),
        pairs(&[("opus", 3), ("(padrão do Codex)", 1), ("(padrão do Claude Code)", 3)])
    );
    // Dois projetos de mesmo nome não se somam: cada um sai com a pasta.
    let same = [project(1, "mono", "/w/mono"), project(2, "mono", "/w/mono/web")];
    let names: Vec<(String, u64)> = usage_groups(&rows, UsageBy::Project, &same).into_iter().map(|g| (g.name, g.tasks)).collect();
    assert_eq!(names, pairs(&[("mono (/w/mono/web)", 3), ("mono (/w/mono)", 1), ("(fora de projetos)", 3)]));
    let total = usage_total(&usage_groups(&rows, UsageBy::Agent, &projects));
    assert_eq!((total.tasks, total.failed, total.cost_usd, total.duration_s), (7, 1, 1.75, 120.0));
}


#[test]
fn texto_de_uso_tem_totais_tabela_e_barras() {
    let groups = vec![
        UsageGroup { name: "web".into(), tasks: 3, failed: 1, cost_usd: 1.0, duration_s: 3700.0, ..Default::default() },
        UsageGroup { name: "mono".into(), tasks: 1, failed: 0, cost_usd: 0.25, duration_s: 30.0, ..Default::default() },
        UsageGroup { name: "grátis".into(), tasks: 1, failed: 0, cost_usd: 0.0, duration_s: 0.0, ..Default::default() },
    ];
    let text = usage_text(&groups, 30, UsageBy::Project, false);
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines[0], "Últimos 30 dias: US$ 1.2500 · 5 tarefa(s) · 1 falha(s) · 1h02m de execução");
    assert_eq!(lines[2], "PROJETO       CUSTO  TAREFAS  FALHAS  TEMPO");
    assert_eq!(lines[3], format!("web      US$ 1.0000        3       1  1h01m  {}", "█".repeat(20)));
    assert_eq!(lines[4], format!("mono     US$ 0.2500        1       0    30s  {}", "█".repeat(5)));
    assert_eq!(lines[5], "grátis   US$ 0.0000        1       0     0s");
    assert_eq!(strip(&usage_text(&groups, 30, UsageBy::Project, true)), text);
    assert!(usage_text(&[], 1, UsageBy::Agent, false).starts_with("Hoje: US$ 0.0000 · 0 tarefa(s)"));
}

#[test]
fn lista_de_modelos_mostra_agent_projeto_e_prompt() {
    let projects = [project(1, "mono", "/w/mono")];
    let tpl = |n: u128, name: &str, project_id: Option<u128>, model: Option<&str>| TaskTemplate {
        id: Uuid::from_u128(n << 96),
        input: TemplateInput {
            name: name.into(),
            agent: AgentKind::Codex,
            prompt: "rode os\ntestes".into(),
            project_id: project_id.map(Uuid::from_u128),
            preset_id: None,
            role: None,
            model: model.map(Into::into),
            effort: None,
            autonomy: Default::default(),
            isolated: false,
        },
        created_at: Utc::now(),
        updated_at: Utc::now(),
    };
    let list = [tpl(0xab, "testes", Some(1), Some("gpt-5")), tpl(0xcd, "x", Some(9), None)];
    let text = templates_text(&list, &projects, &[], false);
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines[0], "NOME    AGENT          PROJETO    ID        PROMPT");
    assert_eq!(lines[1], "testes  Codex · gpt-5  mono       000000ab  rode os testes");
    assert_eq!(lines[2], "x       Codex          (apagado)  000000cd  rode os testes");
    assert!(templates_text(&[], &[], &[], false).starts_with("nenhum modelo"));
}

#[test]
fn linha_do_projeto_mostra_pausa_e_teto() {
    let mut project: av_core::Project = serde_json::from_value(serde_json::json!({
        "id": "3f2a1b4c-9d8e-4000-8000-000000000001", "name": "app", "path": "/w/app", "created_at": "2026-11-24T00:00:00Z"
    }))
    .unwrap();
    assert_eq!(project_line(&project, false), "3f2a1b4c  app  /w/app");
    project.paused = true;
    assert_eq!(project_line(&project, false), "3f2a1b4c  app  /w/app  [pausado]");
    project.check = Some("custom".into());
    project.check_command = Some("pnpm test".into());
    assert_eq!(project_line(&project, false), "3f2a1b4c  app  /w/app  [pausado, suíte: pnpm test]");

    let group: av_core::model::DeliveryGroup = serde_json::from_value(serde_json::json!({
        "agent": "codex", "model": null, "delivered": 5, "accepted": 4, "first_try": 3, "returned": 2,
        "checks": 4, "checks_first": 1, "reviews": 0, "reviews_approved": 0, "accepted_cost": 6.0,
    })).unwrap();
    let text = deliveries(&project, &[group], 30, false);
    assert!(text.starts_with("app: entregas planejadas dos últimos 30 dias (suíte: pnpm test)\n"), "{text}");
    let line = text.lines().find(|line| line.starts_with("Codex")).unwrap();
    assert_eq!(line.split_whitespace().skip(1).collect::<Vec<_>>(), ["padrão", "5", "4", "3/4", "2", "1/4", "-", "US$", "1.50"]);
    assert!(deliveries(&project, &[], 7, false).contains("nenhuma tarefa planejada"));
}

#[test]
fn ps_marca_a_causa_da_falha() {
    let mut t: Task = serde_json::from_value(serde_json::json!({
        "id": Uuid::new_v4(), "agent": "codex", "prompt": "corrigir o login", "cwd": "/p", "status": "failed",
        "created_at": "2026-11-24T00:00:00Z", "started_at": null, "finished_at": null, "exit_code": 1,
        "session_id": null, "cost_usd": null, "summary": null, "retry_of": null, "failure": "rate_limit"
    }))
    .unwrap();
    assert_eq!(ps_prompt(&t, 60), "[limite] corrigir o login");
    t.status = av_core::TaskStatus::Completed;
    assert_eq!(ps_prompt(&t, 60), "corrigir o login");
}

#[test]
fn causa_da_falha_diz_o_que_fazer() {
    assert!(failure_hint(av_core::FailureKind::RateLimit).contains("mais tarde"));
    assert!(failure_hint(av_core::FailureKind::Timeout).contains("--timeout"));
}
