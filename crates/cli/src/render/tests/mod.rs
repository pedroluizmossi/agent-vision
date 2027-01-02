use crate::render::*;
use av_core::{FileChange, FileDiff, TaskReview};

mod bots;
mod plugins;
mod search;
mod watch_usage;
mod workflows;

use crate::render::diff::NO_CHANGES;
use crate::render::events::{delivery_line, session_line};
use av_core::{TaskSpec, TaskWorktree, WorktreeState};

#[test]
fn entrega_no_log_mostra_a_subtarefa_e_nao_fala_pelo_usuario() {
    let item = |status, summary: Option<&str>| av_core::model::DeliveryItem {
        delivery: Uuid::from_u128(1), child: Uuid::from_u128(0xab << 120), status, summary: summary.map(str::to_owned),
    };
    let done = strip(&delivery_line(&item(Some(TaskStatus::Completed), Some("primeira\nsegunda"))));
    assert!(done.starts_with("entrega: ab000000 ") && done.contains("primeira") && !done.contains('\n'), "{done}");
    assert!(done.contains(&strip(&status_label(TaskStatus::Completed))), "{done}");
    assert!(!done.contains("você"));
    assert_eq!(strip(&delivery_line(&item(None, None))), "entrega: ab000000 apagada");
}

#[test]
fn a_linha_da_sessao_so_diz_o_que_veio() {
    assert_eq!(session_line("s1", Some("opus")).as_deref(), Some("sessão s1 (opus)"));
    assert_eq!(session_line("s1", None).as_deref(), Some("sessão s1"));
    assert_eq!(session_line("", Some("opus")).as_deref(), Some("sessão (opus)"), "a de outra máquina vem sem o id");
    assert_eq!(session_line("", None), None);
}

#[test]
fn texto_de_fora_perde_as_sequencias_de_terminal() {
    assert_eq!(strip("\x1b]0;título\x07\x1b[2J\x1b[1;41mfalha\x1b[0m\tfim\r\n"), "falha\tfim\n");
    assert_eq!(strip("\x1b]8;;https://a.b\x1b\\link\x1b]8;;\x1b\\ \x1b(Bok\x07"), "link ok");
    // Sem o fim da sequência, só a linha dela se perde.
    assert_eq!(strip("a\x1b]0;x\nb\x1b[3"), "a\nb");
    assert_eq!(one_line("10%\r20%\x1b[K", 20), "10% 20%");
}

#[test]
fn coluna_conta_a_largura_no_terminal() {
    assert_eq!((width("revisão"), width("🤖 bot"), width("日本語")), (7, 6, 6));
    assert_eq!(one_line("日本語の役割です", 14), "日本語の役割…");
    assert_eq!(one_line("日本語", 6), "日本語");
    let rows = [vec!["🤖".to_owned(), "x".to_owned()], vec!["abc".to_owned(), "y".to_owned()]];
    assert_eq!(table(&[("A", false), ("B", false)], &rows, false), "A    B\n🤖   x\nabc  y\n");
}

#[test]
fn data_de_outro_ano_mostra_o_ano() {
    let at = |s: &str| s.parse::<DateTime<Utc>>().unwrap();
    let now = at("2026-06-15T12:00:00Z");
    assert!(!local_at(at("2026-05-10T12:00:00Z"), now).contains("2026"));
    assert!(local_at(at("2025-05-10T12:00:00Z"), now).starts_with("10/05/2025 "));
}

#[test]
fn detalhe_diz_quando_a_tarefa_da_fila_comeca() {
    let mut t = task(1, None, TaskStatus::Queued, None, "p");
    assert!(start_rows(&t).is_empty());
    t.spec.start_at = Some(Utc::now());
    t.spec.repeat_daily = true;
    t.spec.after = Some(Uuid::from_u128(0xab << 120));
    let rows = start_rows(&t);
    assert!(rows[0].0 == "agendada" && rows[0].1.ends_with(", e repete todo dia"), "{rows:?}");
    assert_eq!(rows[1], ("depois de", "ab000000".to_owned()));
    t.started_at = Some(Utc::now());
    assert!(start_rows(&t).is_empty());
}

#[test]
fn ps_avisa_so_quando_enche_o_limite() {
    assert_eq!(list_cut(12, 30), None);
    assert_eq!(list_cut(0, 0), None);
    assert!(list_cut(30, 30).unwrap().contains("use -n"));
    assert!(list_cut(1000, 5000).unwrap().contains("o máximo"));
}

#[test]
fn aviso_de_versao_so_quando_o_daemon_difere() {
    assert_eq!(version_warning(Some("0.4.1"), "0.4.1"), None);
    let w = version_warning(Some("0.4.0"), "0.4.1").unwrap();
    assert!(w.contains("versão 0.4.0 e a CLI na 0.4.1") && w.contains("av daemon restart"), "{w}");
    assert!(version_warning(None, "0.4.1").unwrap().contains("versão anterior"));
}

#[test]
fn status_do_daemon_com_e_sem_detalhe() {
    assert_eq!(daemon_status("127.0.0.1:7317", None, "0.4.1"), "daemon parado em 127.0.0.1:7317\n");
    let full = serde_json::json!({
        "ok": true, "version": "0.4.1", "uptime_secs": 7500,
        "tasks": { "running": 2, "queued": 1, "processes": 2 }, "terminals": 1, "services": 0,
    });
    assert_eq!(
        daemon_status("127.0.0.1:7317", Some(&full), "0.4.1"),
        "daemon no ar em 127.0.0.1:7317 · versão 0.4.1 · há 2h05m\n\
         tarefas: 2 rodando, 1 na fila · terminais: 1 · serviços: 0\n"
    );
    // Sem o token mestre: só a versão, e o aviso quando ela difere.
    let public = serde_json::json!({ "ok": true, "version": "0.4.0" });
    let text = daemon_status("127.0.0.1:7317", Some(&public), "0.4.1");
    assert!(text.starts_with("daemon no ar em 127.0.0.1:7317 · versão 0.4.0\naviso: o daemon está na versão 0.4.0"), "{text}");
}

fn task(n: u128, parent: Option<u128>, status: TaskStatus, cost: Option<f64>, prompt: &str) -> Task {
    let spec: TaskSpec = serde_json::from_value(serde_json::json!({
        "agent": "claude_code",
        "prompt": prompt,
        "cwd": "/tmp",
    }))
    .unwrap();
    Task {
        origin_dir: None,
        id: Uuid::from_u128(n),
        spec,
        status,
        created_at: Utc::now(),
        started_at: None,
        finished_at: None,
        exit_code: None,
        session_id: None,
        cost_usd: cost,
        cost_estimated: false,
        api_equivalent_usd: None,
        model_used: None,
        summary: None,
        retry_of: None,
        turns: 1,
        worktree: None,
        pull: None,
        parent_id: parent.map(Uuid::from_u128),
        root_id: parent.map(|_| Uuid::from_u128(1)),
        tokens: None,
        usage_by_model: Vec::new(),
        context: None,
        retry: None,
        meter: None,
        agent_folder: None,
        marks: Default::default(),
        limit_resume: None,
        suggestions: Vec::new(),
        wrap_up: None,
        interrupted: false,
        failure: None,
        asking: false,
        waiting: None,
        pinned: false,
        notes: String::new(),
        labels: Vec::new(),
        meta: Default::default(),
        client_ref: None,
        title: None,
        queue: Vec::new(),
        questions: Vec::new(),
        panel_answers: Vec::new(),
        links: Vec::new(),
        closed_at: None,
        commented_at: None,
        dismissed_plan: None,
        asked_by_user: false,
        terminal: None,
    }
}

fn file(path: &str, change: FileChange, add: usize, del: usize, patch: &str) -> FileDiff {
    FileDiff {
        path: path.into(),
        old_path: None,
        change,
        additions: add,
        deletions: del,
        binary: false,
        truncated: false,
        patch: patch.into(),
    }
}

fn review(files: Vec<FileDiff>) -> TaskReview {
    TaskReview {
        additions: files.iter().map(|f| f.additions).sum(),
        deletions: files.iter().map(|f| f.deletions).sum(),
        files,
        omitted: 0,
        target_branch: Some("main".into()),
    }
}

const PATCH: &str = "diff --git a/a.rs b/a.rs\nindex 1..2 100644\n--- a/a.rs\n+++ b/a.rs\n@@ -1,2 +1,2 @@\n contexto\n-velho\n+novo\n";

#[test]
fn arvore_indenta_subtarefas_e_soma_o_custo() {
    let tasks = vec![
        task(1, None, TaskStatus::Completed, Some(0.5), "tarefa raiz"),
        task(2, Some(1), TaskStatus::Failed, Some(0.25), "primeira filha"),
        task(3, Some(2), TaskStatus::Running, None, "neta"),
        task(4, Some(1), TaskStatus::Queued, Some(0.25), "segunda filha"),
    ];
    let text = tree_text(&tasks, Uuid::from_u128(3), false);
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 5, "{text}");
    assert!(lines[0].starts_with("00000000  concluída") && lines[0].contains("US$ 0.5000"), "{}", lines[0]);
    assert!(lines[0].contains("Claude") && lines[0].ends_with("tarefa raiz"));
    assert!(lines[1].starts_with("├─ 00000000  falhou"), "{}", lines[1]);
    assert!(lines[2].starts_with("│  └─ 00000000 ◀  rodando"), "{}", lines[2]);
    assert!(lines[2].ends_with("  -  neta"), "{}", lines[2]);
    assert!(lines[3].starts_with("└─ 00000000  na fila"), "{}", lines[3]);
    assert_eq!(lines[4], "4 tarefas, custo total: US$ 1.0000");
    assert!(!text.contains('\x1b'));
}

#[test]
fn arvore_trata_pai_ausente_como_raiz_e_colore_no_terminal() {
    let tasks = vec![task(5, Some(9), TaskStatus::Completed, None, "órfã")];
    let text = tree_text(&tasks, Uuid::from_u128(1), true);
    assert!(text.contains('\x1b'));
    let plain = strip(&text);
    assert!(plain.starts_with("00000000  concluída"), "{plain}");
    assert!(plain.ends_with("1 tarefa, custo total: US$ 0.0000\n"), "{plain}");
}

#[test]
fn diff_colore_linhas_e_mostra_resumo() {
    let r = review(vec![file("a.rs", FileChange::Modified, 1, 1, PATCH)]);
    let plain = diff_text(&r, false);
    assert!(plain.starts_with(PATCH), "{plain}");
    assert!(plain.ends_with("1 arquivo alterado, +1 -1 (merge vai para main)\n"), "{plain}");

    let colored = diff_text(&r, true);
    assert_eq!(strip(&colored), plain);
    assert!(colored.contains(&"+novo".green().to_string()));
    assert!(colored.contains(&"-velho".red().to_string()));
    assert!(colored.contains(&"@@ -1,2 +1,2 @@".cyan().to_string()));
    assert!(colored.contains(&"diff --git a/a.rs b/a.rs".bold().yellow().to_string()));
    // `---`/`+++` são cabeçalho, não linha removida/adicionada.
    assert!(colored.contains(&"--- a/a.rs".bold().to_string()));
    assert!(colored.contains(&"+++ b/a.rs".bold().to_string()));
}

#[test]
fn diff_pinta_linha_removida_que_parece_cabecalho() {
    let patch = "diff --git a/q.sql b/q.sql\n--- a/q.sql\n+++ b/q.sql\n@@ -1,2 +1,2 @@\n--- comentário\n+++ novo\n";
    let r = review(vec![file("q.sql", FileChange::Modified, 1, 1, patch)]);
    let colored = diff_text(&r, true);
    assert!(colored.contains(&"--- comentário".red().to_string()), "{colored}");
    assert!(colored.contains(&"+++ novo".green().to_string()), "{colored}");
    assert!(colored.contains(&"--- a/q.sql".bold().to_string()));
}

#[test]
fn diff_avisa_binario_cortado_omitido_e_vazio() {
    let mut bin = file("img.png", FileChange::Added, 0, 0, "");
    bin.binary = true;
    let mut big = file("b.rs", FileChange::Modified, 1, 0, "@@ -0,0 +1 @@\n+x\n");
    big.truncated = true;
    let mut r = review(vec![bin, big]);
    r.omitted = 3;
    r.target_branch = None;
    let text = diff_text(&r, false);
    assert!(text.contains("img.png (novo, binário)"), "{text}");
    assert!(text.contains("… patch cortado (grande demais)"));
    assert!(text.contains("… 3 arquivos ficaram de fora do diff"));
    assert!(text.ends_with("5 arquivos alterados, +1 -0 (projeto com HEAD destacado)\n"), "{text}");

    assert_eq!(diff_text(&review(vec![]), false), NO_CHANGES);
    assert_eq!(diff_stat(&review(vec![]), true), NO_CHANGES);
}

#[test]
fn stat_alinha_arquivos_e_escala_a_barra() {
    let mut renamed = file("novo.rs", FileChange::Renamed, 0, 0, "");
    renamed.old_path = Some("velho.rs".into());
    let r = review(vec![
        file("src/longo/arquivo.rs", FileChange::Modified, 3, 2, PATCH),
        file("x", FileChange::Added, 80, 0, ""),
        renamed,
    ]);
    let text = diff_stat(&r, false);
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines[0], "M src/longo/arquivo.rs |     5 ++-");
    assert_eq!(lines[1], format!("A x{} |    80 {}", " ".repeat(19), "+".repeat(40)));
    assert_eq!(lines[2], "R velho.rs → novo.rs   |     0 ");
    assert_eq!(lines[3], "3 arquivos alterados, +83 -2 (merge vai para main)");
    assert_eq!(strip(&diff_stat(&r, true)), text);
}

#[test]
fn merge_e_descarte_mostram_commit_e_branch() {
    let mut t = task(7, None, TaskStatus::Completed, None, "p");
    t.worktree = Some(TaskWorktree {
        target: None,
        repo: "/r".into(),
        name: "av-7".into(),
        path: "/w".into(),
        dir: "/w".into(),
        branch: "av/00000000".into(),
        base: "abc".into(),
        start: None,
        start_unknown: false,
        trail: Vec::new(),
        published: Vec::new(),
        commit: Some("0123456789abcdef".into()),
        merged_at: None,
        turn_base_tree: None,
        state: WorktreeState::Merged,
        cleanup_pending: false,
        delivery: None,
        unchanged: false,
    });
    let m = strip(&merged(&t));
    assert!(m.contains("(commit 01234567)") && m.contains("branch av/00000000 removidas"), "{m}");
    let d = strip(&discarded(&t));
    assert!(d.contains("descartada; branch av/00000000 apagada"), "{d}");

    // A pasta ou a branch que não saiu fica para o daemon: a CLI não pode dizer que já foi.
    t.worktree.as_mut().unwrap().cleanup_pending = true;
    let m = strip(&merged(&t));
    assert!(m.contains("mesclado no projeto (commit 01234567); a remoção da worktree e da branch av/00000000 ficou pendente"), "{m}");
    let d = strip(&discarded(&t));
    assert!(d.contains("descartada; a remoção da pasta e da branch av/00000000 ficou pendente"), "{d}");
    for text in [m, d] {
        assert!(text.ends_with("o daemon tenta de novo") && !text.contains("removidas") && !text.contains("apagada"), "{text}");
    }
}

#[test]
fn ps_mostra_fixada_subtarefa_e_etiquetas() {
    let mut t = task(2, Some(1), TaskStatus::Running, None, "corrigir   o\nlogin");
    assert_eq!(ps_prompt(&t, 60), "↳ corrigir o login");
    t.pinned = true;
    t.labels = vec!["bug".into(), "sprint-12".into()];
    assert_eq!(ps_prompt(&t, 60), "📌 ↳ corrigir o login #bug #sprint-12");
    // As marcas ficam; o prompt é que encolhe.
    let long = task(3, None, TaskStatus::Running, None, &"x".repeat(80));
    let long = Task { labels: vec!["bug".into()], ..long };
    let cell = ps_prompt(&long, 30);
    assert!(cell.ends_with("… #bug") && cell.chars().count() == 30, "{cell}");
    assert_eq!(labels_text(&long), "00000000 #bug");
    assert_eq!(labels_text(&task(4, None, TaskStatus::Queued, None, "p")), "00000000 sem etiquetas");
}

#[test]
fn run_mostra_espera_e_link_de_comparacao() {
    let mut t = task(1, None, TaskStatus::Queued, None, "p");
    assert_eq!(waiting(&t), None);
    t.spec.after = Some(Uuid::from_u128(0xabcdef12 << 96));
    assert_eq!(waiting(&t).unwrap(), "  começa quando abcdef12 terminar bem");
    t.spec.start_at = Some(Utc::now());
    t.spec.repeat_daily = true;
    assert!(waiting(&t).unwrap().contains("; agendada para ") && waiting(&t).unwrap().ends_with(", e repete todo dia"));

    let tasks = [t, task(2, None, TaskStatus::Queued, None, "p"), task(3, None, TaskStatus::Queued, None, "p")];
    let hint = compare_hint(&tasks);
    assert_eq!(hint, format!("compare no app: #/compare?ids={},{},{}\n", tasks[0].id, tasks[1].id, tasks[2].id));
    assert_eq!(compare_hint(&tasks[..1]), "");
}

#[test]
fn comentario_padrao_traz_resultado_branch_e_custo() {
    let mut t = task(5, None, TaskStatus::Completed, Some(0.4567), "p");
    t.summary = Some("  Corrigi o login.\n".into());
    assert_eq!(
        default_comment(&t),
        "Resultado da tarefa do Claude Code (concluída) delegada pelo agent-vision:\n\nCorrigi o login.\n\nCusto: US$ 0.46"
    );
    t.cost_usd = None;
    t.summary = None;
    t.worktree = Some(TaskWorktree {
        target: None,
        repo: "/r".into(),
        name: "av-5".into(),
        path: "/w".into(),
        dir: "/w".into(),
        branch: "av/00000005".into(),
        base: "abc".into(),
        start: None,
        start_unknown: false,
        trail: Vec::new(),
        published: Vec::new(),
        commit: None,
        merged_at: None,
        turn_base_tree: None,
        state: WorktreeState::Active,
        cleanup_pending: false,
        delivery: None,
        unchanged: false,
    });
    assert!(default_comment(&t).ends_with("(o agent não deixou mensagem final)\n\nBranch: av/00000005"));
}

#[test]
fn importacao_lista_contagens_e_avisos() {
    let report = av_core::bundle::ImportReport {
        presets_created: 2,
        presets_updated: 1,
        projects_updated: 1,
        label_rules_added: 4,
        favorites_added: 2,
        connections_created: 0,
        skills_created: 0,
        warnings: vec!["projeto /x não existe aqui".into()],
        ..Default::default()
    };
    assert_eq!(
        import_text(&report),
        "presets: 2 criado(s), 1 atualizado(s)\n\
         projetos: 1 atualizado(s)\nregras de etiqueta: 4 adicionada(s)\nprompts favoritos: 2 adicionado(s)\n\
         aviso: projeto /x não existe aqui\n"
    );
    let bots = av_core::bundle::ImportReport { bots_created: 1, schedules_created: 2, ..Default::default() };
    assert!(import_text(&bots).contains("bots: 1 criado(s), 0 atualizado(s)\nagendamentos: 2 criado(s) (desligados)"));
}

#[test]
fn favoritos_numerados_e_lista_vazia() {
    assert!(favorites_text(&[]).starts_with("nenhum prompt favorito"));
    let list: Vec<String> = (1..=10).map(|i| format!("p{i}")).collect();
    let text = favorites_text(&list);
    assert!(text.starts_with(" 1. p1\n"));
    assert!(text.ends_with("10. p10\n"));
    assert_eq!(favorites_text(&["linha\noutra".into()]), "1. linha outra\n");
    assert!(preferences_text(&[]).starts_with("nenhuma preferência"));
}
