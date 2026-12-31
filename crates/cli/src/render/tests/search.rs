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
        hits: vec![av_core::SearchHit { seq: 1, kind: "message".into(), snippet: "o \u{2}login\u{3} quebrou".into(), author: None }],
    }];
    let text = search_text(&results, false);
    assert!(text.starts_with(&format!("abcdef12  {:<21}  {:<11}  corrigir login\n", "concluída", "Codex")));
    assert!(text.contains("mensagem    o login quebrou"));
    assert!(search_text(&results, true).contains("\x1b[1;33mlogin\x1b[0m"));
    assert_eq!(search_text(&[], false), "nada encontrado\n");
}

#[test]
fn limpeza_diz_o_que_foi_ou_seria_apagado() {
    let report = av_core::PruneReport { tasks: 3, subtasks: 2, skipped: 1, dry_run: true, freed_bytes: 0 };
    assert_eq!(
        prune_text(&report, 30),
        "3 tarefa(s) com mais de 30 dia(s) seriam apagadas, mais 2 subtarefa(s); 1 pulada(s) porque não deu para apagar agora"
    );
}
