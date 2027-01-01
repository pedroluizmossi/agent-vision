use crate::render::*;
use crate::plugin::{ManifestView, PluginConfig, PluginEntry, PluginLogLine};
use serde_json::json;

fn manifest() -> ManifestView {
    serde_json::from_value(json!({
        "id": "fluxo", "name": "Fluxo", "version": "0.2.0", "description": "Move as tarefas.",
        "command": ["bin/plugin", "--stdio"],
        "contributes": { "events": true, "tools": true, "work_items": { "label": "Jira" } },
        "permissions": { "network": false, "scopes": ["tasks:read", "tasks:write"], "max_autonomy": "full" }
    }))
    .unwrap()
}

fn entry(status: &str, runtime: &str) -> PluginEntry {
    serde_json::from_value(json!({
        "id": "fluxo", "status": status, "dir": "/p/fluxo", "manifest": manifest(), "enabled": status == "enabled",
        "digest": format!("sha256:{}", "ab".repeat(32)),
        "changes": if status == "needs_approval" { json!(["network"]) } else { json!([]) },
        "runtime": runtime, "runtime_reason": if runtime == "blocked" { json!("sandbox indisponível") } else { json!(null) },
        "approved": { "network": false }
    }))
    .unwrap()
}

#[test]
fn permissoes_mostram_cada_escopo_a_autonomia_e_o_aviso_de_codigo() {
    let text = plugin_permissions(&manifest(), &["scopes".into()], &[("tasks:read", "Ler tarefas"), ("tasks:write", "Criar tarefas")]);
    assert!(text.starts_with("Fluxo (fluxo) 0.2.0\n  Move as tarefas.\n"), "{text}");
    assert!(text.contains("Mudou desde a última aprovação: scopes\n"));
    assert!(text.contains("Rede: desligada\n"));
    assert!(text.contains("  tasks:read: Ler tarefas\n  tasks:write: Criar tarefas\n"));
    assert!(text.contains("Autonomia máxima das tarefas que ele cria: total (sem sandbox nem aprovações)\n"));
    assert!(text.contains("pode executar código"));
    assert!(text.contains("Oferece: recebe as mudanças das tarefas; ferramentas para os agents; fonte de work items (Jira)\n"));
    assert!(text.ends_with("Comando (no sandbox): bin/plugin --stdio\n"));

    let mut m = manifest();
    m.permissions = Default::default();
    m.contributes = Default::default();
    m.provides = Some(crate::plugin::ProvidesView { label: "GitLab".into(), capabilities: ["work_items", "pulls", "git_auth", "code_insights"].map(str::to_owned).into() });
    assert!(plugin_permissions(&m, &[], &[]).contains("Oferece: integração com GitLab (itens de trabalho, pull requests e CI, login do git, análise do código)\n"));
    m.provides = None;
    m.contributes = serde_json::from_value(serde_json::json!({ "triggers": [{ "id": "alerta", "label": "Alerta novo" }, { "id": "queda", "label": "Queda" }] })).unwrap();
    assert!(plugin_permissions(&m, &[], &[]).contains("Oferece: eventos que podem disparar os bots em que você os escolher (Alerta novo, Queda)\n"));
    m.contributes = Default::default();
    let text = plugin_permissions(&m, &[], &[]);
    assert!(text.contains("Escopos da API: nenhum\n") && text.contains("Oferece: nada além de rodar\n"));
    assert!(!text.contains("executar código") && !text.contains("Autonomia"));

    let mut own = manifest();
    own.secrets = serde_json::from_value(json!([{ "name": "CHAVE", "label": "Chave da API" }])).unwrap();
    own.http = serde_json::from_value(json!([{ "host": "api.exemplo.com", "secret": "CHAVE" }])).unwrap();
    let text = plugin_permissions(&own, &[], &[]);
    assert!(text.contains("só para ele: Chave da API\n") && text.contains("chama por ele: api.exemplo.com\n"), "{text}");

    // `workflows:run` também executa código e precisa exibir o aviso.
    let mut wf = manifest();
    wf.permissions.scopes = vec!["workflows:run".into()];
    wf.permissions.max_autonomy = Some("full".into());
    let text = plugin_permissions(&wf, &[], &[("workflows:run", "Rodar workflows")]);
    assert!(text.contains("pode executar código"), "{text}");
    assert!(text.contains("total (sem sandbox nem aprovações)"), "{text}");
}

#[test]
fn acoes_liberadas_ao_ligar_mostram_onde_aparecem() {
    let acao = |id: &str, label: &str, location: &str| crate::plugin::ActionView { id: id.into(), label: label.into(), location: location.into() };
    let todas = [acao("agenda", "Meus TODOs", "screen"), acao("capture", "Criar TODO", "palette"), acao("pilula", "Hoje", "composer_chip")];
    let text = plugin_granted_actions(&todas, 3);
    assert!(text.contains("  Meus TODOs (tela própria)\n  Criar TODO (paleta de comandos)\n  Hoje (acima do campo de mensagem)\n"), "{text}");
    assert!(plugin_granted_actions(&[], 2).contains("nada liberado"));
    assert_eq!(plugin_granted_actions(&[], 0), "");
}

#[test]
fn linha_do_plugin_com_estado_e_motivo() {
    assert_eq!(plugin_line(&entry("disabled", "not_started"), false), "fluxo                0.2.0      sha256:abababababab desligado");
    assert_eq!(plugin_line(&entry("enabled", "running"), false), "fluxo                0.2.0      sha256:abababababab ligado · rodando");
    let mut changed = entry("enabled", "running");
    changed.content_changed = true;
    assert!(plugin_line(&changed, false).ends_with("ligado · rodando (o conteúdo mudou desde a aprovação)"));
    assert!(plugin_line(&entry("enabled", "blocked"), false).ends_with("ligado · bloqueado: sandbox indisponível"));
    assert!(plugin_line(&entry("needs_approval", "not_started"), false).ends_with("precisa de aprovação: mudou: network"));
    let mut invalid = entry("invalid", "not_started");
    invalid.manifest = None;
    invalid.error = Some("api\nerrada".into());
    invalid.digest = None;
    assert_eq!(plugin_line(&invalid, false), "fluxo                -          -                   inválido: api errada");
    // O que a CLI não usa continua no `--json`.
    assert_eq!(serde_json::to_value(entry("enabled", "running")).unwrap()["approved"], json!({ "network": false }));
}

#[test]
fn configuracao_mostra_valor_e_o_que_o_campo_aceita() {
    let config: PluginConfig = serde_json::from_value(json!({
        "schema": { "fields": [
            { "key": "board", "label": "Quadro", "type": "select", "options": [{ "value": "a", "label": "A" }, { "value": "b", "label": "B" }] },
            { "key": "dry", "label": "Simular", "type": "boolean", "description": "Não faz nada." },
            { "key": "prefix", "label": "Prefixo", "type": "text" }
        ]},
        "values": { "board": "a", "dry": false }
    }))
    .unwrap();
    assert_eq!(
        plugin_config_text(&config),
        "board = a   (Quadro; a | b)\ndry = false   (Simular; true | false)\n    Não faz nada.\nprefix = (vazio)   (Prefixo; text)\n"
    );
    assert_eq!(plugin_config_text(&PluginConfig { schema: None, values: Default::default() }), "este plugin não tem configurações\n");
}

#[test]
fn linha_do_log_com_fluxo_e_nivel() {
    let line = PluginLogLine { at: Utc::now(), stream: "plugin".into(), level: Some("warn".into()), line: "cuidado".into() };
    assert!(plugin_log_line(&line, false).ends_with(" [plugin] warn cuidado"));
    let line = PluginLogLine { level: None, stream: "stderr".into(), ..line };
    assert!(plugin_log_line(&line, false).ends_with(" [stderr] cuidado"));
}

#[test]
fn relatorio_do_check_e_da_instalacao() {
    let report: av_daemon::plugin_dev::CheckReport = serde_json::from_value(json!({
        "steps": [
            { "name": "initialize", "ok": true, "detail": "respondeu", "millis": 12 },
            { "name": "shutdown", "ok": false, "detail": "não saiu", "millis": 2000 }
        ],
        "stderr": ["no ar"], "log": ["[info] oi"]
    }))
    .unwrap();
    assert_eq!(
        plugin_check_report(&report, false),
        "no sandbox:\nok: initialize (12 ms): respondeu\nerro: shutdown (2000 ms): não saiu\nlog do plugin:\n  [info] oi\nsaída de erro:\n  no ar\n"
    );
}

#[test]
fn validacao_mostra_o_erro_ou_o_que_o_plugin_pede() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("fluxo");
    std::fs::create_dir_all(dir.join("bin")).unwrap();
    std::fs::write(dir.join("bin/plugin"), "#!/bin/sh\n").unwrap();
    std::fs::write(dir.join("plugin.toml"), "id = \"fluxo\"\nname = \"Fluxo\"\nversion = \"1\"\napi = 9\ncommand = [\"bin/plugin\"]\n").unwrap();
    let text = plugin_validation(&av_daemon::plugin_dev::validate(&dir), false);
    assert!(text.contains("erro: manifesto inválido: `api` = 9"), "{text}");

    std::fs::write(dir.join("plugin.toml"), "id = \"fluxo\"\nname = \"Fluxo\"\nversion = \"1\"\napi = 1\ncommand = [\"bin/plugin\"]\n").unwrap();
    let text = plugin_validation(&av_daemon::plugin_dev::validate(&dir), false);
    assert!(text.contains("ok: manifesto e esquema das configurações válidos\n"), "{text}");
    assert!(text.contains("  Comando (no sandbox): bin/plugin\n"), "{text}");
    #[cfg(target_os = "linux")]
    assert!(text.contains("ok: o sandbox aceita o executável"), "{text}");
}

#[test]
fn status_do_mcp_mostra_o_peso_de_cada_fonte() {
    let text = hub_status_text(&json!({
        "tools": [{ "name": "jira__criar", "source": "mcp:jira" }], "skipped": [],
        "sources": [{ "source": "mcp:jira", "tools": 1, "bytes": 8420, "loaded_bytes": null, "instructions_bytes": 60 }],
    }));
    assert!(text.contains("peso: mcp:jira: 8,4 KB em definições, 0,1 KB em instruções\n"), "{text}");
}
