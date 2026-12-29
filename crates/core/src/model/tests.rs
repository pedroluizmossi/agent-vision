use super::*;

#[test]
fn pergunta_no_comeco_da_resposta_mesmo_com_marcas() {
    for text in ["Pergunta: qual porta?", "**Pergunta:** qual porta?", "## pergunta: qual porta?", "\n> Question: which port?"] {
        assert!(asks_question(text), "{text}");
    }
    // O modelo contou antes o que já fez: vale a linha da pergunta seguida das opções.
    for text in [
        "Criei a lista.\n\nPergunta: qual cor?\n\n- A) Azul (recomendada)\n- B) Verde\n\nDepois eu crio o arquivo.",
        "Pronto.\n**Pergunta:** qual cor\nda marca?\n**A)** Azul\n**B)** Verde",
    ] {
        assert!(asks_question(text), "{text}");
    }
    for text in ["Criei a lista.\n\nPergunta: qual cor?", "Texto\nPergunta: x?\nB) um\nC) dois", "A) um\nB) dois"] {
        assert!(!asks_question(text), "{text}");
    }
    for text in ["Feito. Pergunta: vale?", "Perguntas frequentes", "", "Pergunta"] {
        assert!(!asks_question(text), "{text}");
    }
}

#[test]
fn predicados_do_estado() {
    use TaskStatus::*;
    // (estado, CLI fechada, trabalho acabou, terminou bem)
    for (status, idle, settled, succeeded) in [
        (Queued, false, false, false),
        (Running, false, false, false),
        (Waiting, true, false, false),
        (Blocked, true, false, false),
        (Review, true, true, true),
        (Completed, true, true, true),
        (Failed, true, true, false),
        (Cancelled, true, true, false),
    ] {
        assert_eq!((status.is_idle(), status.is_settled(), status.succeeded()), (idle, settled, succeeded), "{status:?}");
        assert_eq!(status.as_str().parse::<TaskStatus>(), Ok(status));
        assert_eq!(serde_json::to_value(status).unwrap(), status.as_str());
    }
}

#[test]
fn etiquetas_sao_normalizadas() {
    let input = ["  Bug ", "bug", "Sprint 12", "", "v1.2_rc"].map(String::from);
    assert_eq!(normalize_labels(&input).unwrap(), vec!["bug", "sprint-12", "v1.2_rc"]);
    assert!(normalize_labels(&["a/b".into()]).is_err());
    assert!(normalize_labels(&["x".repeat(MAX_LABEL_LEN + 1)]).is_err());
    let many: Vec<String> = (0..=MAX_LABELS).map(|i| format!("e{i}")).collect();
    assert!(normalize_labels(&many).is_err());
    assert_eq!(normalize_label("Ação").unwrap().as_deref(), Some("ação"));
}

#[test]
fn meta_confere_chave_valor_e_quantidade() {
    for ok in ["workflow.step", "a.b", "ci.run-1_x.y", &format!("w.{}", "x".repeat(MAX_META_KEY_LEN - 2))] {
        assert!(validate_meta_key(ok).is_ok(), "{ok}");
    }
    let long = format!("w.{}", "x".repeat(MAX_META_KEY_LEN - 1));
    for bad in ["", "semponto", ".step", "workflow.", "Workflow.step", "work flow.x", "w.\"x", "ação.x", &long] {
        assert!(validate_meta_key(bad).is_err(), "{bad}");
    }
    assert_eq!(meta_namespace("workflow.step.sub"), "workflow");
    assert!(validate_meta_value("w.x", &"v".repeat(MAX_META_VALUE_LEN)).is_ok());
    assert!(validate_meta_value("w.x", &"v".repeat(MAX_META_VALUE_LEN + 1)).is_err());
    let full: std::collections::BTreeMap<String, String> =
        (0..MAX_META_KEYS).map(|i| (format!("w.k{i}"), "v".into())).collect();
    assert!(validate_meta(&full).is_ok());
    let mut over = full.clone();
    over.insert("w.extra".into(), "v".into());
    assert!(validate_meta(&over).is_err());
}

#[test]
fn client_ref_aceita_so_o_formato_combinado() {
    assert!(valid_client_ref("ci:run-42.7_a").is_ok());
    assert!(valid_client_ref(&"a".repeat(MAX_CLIENT_REF_LEN)).is_ok());
    for bad in ["", "com espaço", "a/b", "ação", &"a".repeat(MAX_CLIENT_REF_LEN + 1)] {
        assert!(valid_client_ref(bad).is_err(), "{bad}");
    }
}

fn server(name: &str, url: &str, token_env: Option<&str>) -> McpServerRef {
    McpServerRef { name: name.into(), url: url.into(), token_env: token_env.map(str::to_owned) }
}

#[test]
fn servidores_mcp_sao_validados_e_normalizados() {
    let ok = validate_mcp_servers(&[
        server(" jira ", "https://mcp.exemplo.com/mcp/", Some(" JIRA_TOKEN ")),
        server("local-1", "http://127.0.0.1:9000/mcp", None),
        server("v6", "http://[::1]:8080", Some("")),
        server("casa", "HTTP://LocalHost:3000", None),
    ])
    .unwrap();
    assert_eq!(ok[0], server("jira", "https://mcp.exemplo.com/mcp", Some("JIRA_TOKEN")));
    assert_eq!(ok[2].token_env, None);
    assert!(validate_mcp_servers(&[]).unwrap().is_empty());

    let bad = |s: McpServerRef| validate_mcp_servers(&[s]).unwrap_err();
    for name in ["", "Jira", "a b", "a__b", "ação", &"x".repeat(33), "agent_vision", "code_index"] {
        bad(server(name, "https://x.com", None));
    }
    // http:// só em loopback; nada de usuário, query ou fragmento.
    for url in [
        "ftp://x.com",
        "http://x.com",
        "http://127.0.0.1.nip.io",
        "http://localhost.exemplo.com",
        "https://u:p@x.com",
        "https://x.com/?token=1",
        "https://x.com/#a",
        "https://",
    ] {
        assert!(bad(server("s", url, None)).contains("servidor s"), "{url}");
    }
    for var in ["jira_token", "1TOKEN", "TOKEN-X", "TOKEN X", &format!("A{}", "B".repeat(64))] {
        bad(server("s", "https://x.com", Some(var)));
    }
    assert!(validate_mcp_servers(&[server("a", "https://x.com", None), server("a", "https://y.com", None)]).is_err());
    let many: Vec<McpServerRef> =
        (0..=MAX_MCP_SERVERS).map(|i| server(&format!("s{i}"), "https://x.com", None)).collect();
    assert!(validate_mcp_servers(&many).is_err());
    assert!(validate_mcp_servers(&many[..MAX_MCP_SERVERS]).is_ok());
}

#[test]
fn loopback_confere_o_host_inteiro() {
    for url in ["http://localhost", "http://127.0.0.1:80/x", "http://127.9.9.9", "http://[::1]:8080/mcp"] {
        assert!(is_loopback_url(url), "{url}");
    }
    for url in ["http://127.evil.com", "http://localhost.evil.com", "http://10.0.0.1", "https://exemplo.com"] {
        assert!(!is_loopback_url(url), "{url}");
    }
}

#[test]
fn reconhece_as_causas_comuns_de_falha() {
    assert_eq!(FailureKind::classify("API Error: 429 Too Many Requests"), Some(FailureKind::RateLimit));
    assert_eq!(FailureKind::classify("Claude AI usage limit reached|1764000000"), Some(FailureKind::RateLimit));
    // O texto do Claude Code 2.1.358, com o nome da janela no meio.
    for text in ["You've hit your 5-hour limit · resets 11:30am (America/Sao_Paulo)", "You've hit your weekly limit · resets Mon 9am", "You've hit your limit"] {
        assert_eq!(FailureKind::classify(text), Some(FailureKind::RateLimit), "{text}");
    }
    assert_eq!(FailureKind::classify("the ball hit your car\nlimit the search to src"), None);
    assert_eq!(FailureKind::classify("Invalid API key · Please run /login"), Some(FailureKind::Auth));
    assert_eq!(FailureKind::classify("Prompt is too long"), Some(FailureKind::Context));
    // A contagem de tokens tem `429` dentro: é contexto, não limite de taxa.
    assert_eq!(FailureKind::classify("prompt is too long: 214290 tokens > 200000 maximum"), Some(FailureKind::Context));
    assert_eq!(FailureKind::classify("erro no pedido req_4011abc"), None);
    assert_eq!(FailureKind::classify("HTTP 401: credenciais"), Some(FailureKind::Auth));
    assert_eq!(FailureKind::classify("stream error: connect ECONNREFUSED 1.2.3.4:443"), Some(FailureKind::Network));
    assert_eq!(FailureKind::classify("o teste falhou"), None);
    // Erro de sintaxe do shell na saída de qualquer CLI: não é a rede.
    assert_eq!(FailureKind::classify("bash: -c: line 1: unexpected EOF while looking for matching `\"'"), None);
}
