use crate::render::*;

#[test]
fn linha_do_token_com_escopo_nao_mostra_valor() {
    let token = av_core::store::ApiToken {
        id: "abcdef12-0000-0000-0000-000000000000".parse().unwrap(),
        name: "ci".into(),
        scopes: vec!["events:read".into(), "tasks:read".into()],
        created_at: "2026-11-24T00:00:00Z".parse().unwrap(),
        last_used_at: None,
    };
    let line = api_token_line(&token, false);
    assert!(line.starts_with("abcdef12  ci  events:read tasks:read  criado "), "{line}");
    assert!(line.ends_with("nunca usado"), "{line}");
}

#[test]
fn busca_mostra_tarefa_e_trechos_destacados() {
    let task: av_core::Task = serde_json::from_value(serde_json::json!({
        "id": "abcdef12-0000-0000-0000-000000000000", "agent": "codex", "prompt": "corrigir login\nmais",
        "cwd": "/p", "status": "completed", "created_at": "2026-11-24T00:00:00Z", "started_at": null,
        "finished_at": null, "exit_code": null, "session_id": null, "cost_usd": null, "summary": null,
        "retry_of": null
    }))
    .unwrap();
    let results = vec![av_core::SearchResult {
        task,
        hits: vec![av_core::SearchHit { seq: 1, kind: "message".into(), snippet: "o \u{2}login\u{3} quebrou".into(), author: None, cited: false, origin: None }],
    }];
    let text = search_text(&results, false);
    assert!(text.starts_with(&format!("abcdef12  {:<21}  {:<11}  corrigir login\n", "concluída", "Codex")));
    assert!(text.contains("mensagem    o login quebrou"));
    assert!(search_text(&results, true).contains("\x1b[1;33mlogin\x1b[0m"));
    assert_eq!(search_text(&[], false), "nada encontrado\n");
}

/// O trecho vem da saída de uma CLI, e o prompt pode trazer um terminal colado: a busca não limpa a tela nem troca o título.
#[test]
fn busca_tira_as_sequencias_de_terminal_do_trecho_e_do_prompt() {
    let task: av_core::Task = serde_json::from_value(serde_json::json!({
        "id": "abcdef12-0000-0000-0000-000000000000", "agent": "codex", "prompt": "ver \u{1b}[2Jlogin",
        "cwd": "/p", "status": "failed", "created_at": "2026-11-24T00:00:00Z", "started_at": null,
        "finished_at": null, "exit_code": null, "session_id": null, "cost_usd": null, "summary": null,
        "retry_of": null
    }))
    .unwrap();
    let snippet = "\u{1b}]0;x\u{7}\u{1b}[31mfalha no \u{2}login\u{3}\u{1b}[0m".to_owned();
    // O nome de quem escreveu também é texto de fora (o de um bot, por exemplo).
    let author = Some("Cuida\u{1b}[2J do CI".to_owned());
    let results = vec![av_core::SearchResult { task, hits: vec![
        av_core::SearchHit { seq: 1, kind: "error".into(), snippet, author: None, cited: false, origin: None },
        av_core::SearchHit { seq: 2, kind: "user".into(), snippet: "rode".into(), author, cited: false, origin: None },
    ] }];
    let text = search_text(&results, false);
    assert!(!text.contains(|c: char| c.is_control() && c != '\n'), "{text:?}");
    assert!(text.contains("ver login\n") && text.contains("erro        falha no login\n"), "{text:?}");
    assert!(text.contains("Cuida do CI rode\n"), "{text:?}");
    assert!(search_text(&results, true).contains("falha no \x1b[1;33mlogin\x1b[0m\n"));
}

#[test]
fn limpeza_diz_o_que_foi_ou_seria_apagado() {
    let report = av_core::PruneReport { tasks: 3, subtasks: 2, skipped: 1, dry_run: true, freed_bytes: 0 };
    assert_eq!(
        prune_text(&report, 30),
        "3 tarefa(s) com mais de 30 dia(s) seriam apagadas, mais 2 subtarefa(s); 1 pulada(s) porque não deu para apagar agora"
    );
}
