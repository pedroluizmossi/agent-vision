use std::path::PathBuf;
use std::sync::Mutex;

use av_plugin_sdk::codes;
use serde_json::{Value, json};

use super::*;
use crate::testing::ask_daemon;

fn catalog() -> Value {
    json!([
        { "name": "memory_query", "inputSchema": { "type": "object",
            "properties": { "query": {}, "workspace": {}, "project": {}, "global": { "type": "boolean" } }, "required": ["query", "project"] } },
        { "name": "memory_write_page", "inputSchema": { "type": "object" } },
        { "name": "memory_delete_page", "inputSchema": { "type": "object" } },
        { "name": "memory_nova", "inputSchema": { "type": "object" } },
    ])
}

fn context(config: Value, autonomy: &str) -> Value {
    json!({ "config": config, "folder": "/projeto", "autonomy": autonomy })
}

/// Um daemon com o servidor e a CLI no ar. Devolve a resposta e o que foi pedido.
fn ask(method: &str, params: Value) -> (Value, Vec<(String, Value)>) {
    let asked = Mutex::new(Vec::new());
    let reply = ask_daemon(&OFFICIAL, method, params, |method, params| {
        asked.lock().unwrap().push((method.to_owned(), params.clone()));
        Ok(match method {
            "server/info" => json!({ "url": "http://127.0.0.1:49374" }),
            "server/tools" => json!({ "tools": catalog() }),
            "server/call" => json!({ "content": [{ "type": "text", "text": params["arguments"].to_string() }] }),
            "cli/run" => {
                let out = match params["args"].as_array().unwrap().iter().filter_map(Value::as_str).collect::<Vec<_>>()[..] {
                    ["doctor", "--json"] => json!({ "server": "http://127.0.0.1:49374/", "workspace": "default", "project": "app" }).to_string(),
                    ["call"] => catalog().to_string(),
                    ["call", "memory_status", _] => return Ok(json!({ "ok": false, "stderr": "INFO x\nError: Mcp error: page x not found\n" })),
                    ["call", _, arguments] => arguments.to_owned(),
                    ref other => panic!("{other:?}"),
                };
                json!({ "ok": true, "stdout": out })
            }
            other => panic!("{other}"),
        })
    });
    (reply, asked.into_inner().unwrap())
}

#[test]
fn so_as_ferramentas_das_listas_sem_os_campos_de_escopo_e_com_quem_grava_marcado() {
    for transport in ["auto", "server", "cli"] {
        let (reply, _) = ask("tools/list", json!({ "context": context(json!({ "transport": transport }), "full") }));
        let tools = reply["tools"].as_array().unwrap();
        let seen: Vec<_> = tools.iter().map(|t| (t["name"].as_str().unwrap(), t["annotations"]["readOnlyHint"] == true)).collect();
        assert_eq!(seen, [("memory_query", true), ("memory_write_page", false)], "administração e ferramenta nova ficam de fora");
        let schema = &tools[0]["inputSchema"];
        assert_eq!((schema["properties"].as_object().unwrap().len(), &schema["required"]), (2, &json!(["query"])));
        assert!(reply["instructions"].as_str().unwrap().contains("não passe workspace nem project"));
    }
}

#[test]
fn no_servidor_o_projeto_da_pasta_substitui_o_que_o_agent_pediu() {
    let call = |arguments: Value, config: Value| {
        let (reply, asked) = ask("tools/call", json!({ "name": "memory_query", "arguments": arguments, "context": context(config, "read_only") }));
        (serde_json::from_str::<Value>(reply["content"][0]["text"].as_str().unwrap()).unwrap(), asked)
    };
    let (sent, asked) = call(json!({ "query": "wal", "project": "outro", "cwd": "/" }), json!({}));
    assert_eq!(sent, json!({ "query": "wal", "workspace": "default", "project": "app" }));
    assert!(asked.iter().any(|(method, params)| method == "cli/run" && params["folder"] == "/projeto"), "quem acha o projeto é a pasta");
    assert_eq!(call(json!({ "global": true, "project": "x" }), json!({})).0, json!({ "global": true }));
    let (sent, asked) = call(json!({}), json!({ "transport": "server", "project": "escrito" }));
    assert_eq!(sent, json!({ "workspace": "default", "project": "escrito" }));
    assert!(asked.iter().all(|(method, _)| method != "cli/run"), "com o projeto escrito, a CLI não é precisa");
}

#[test]
fn pela_cli_a_chamada_roda_na_pasta_e_o_erro_dela_vira_erro_da_ferramenta() {
    let cli = |name: &str| ask("tools/call", json!({ "name": name, "arguments": { "query": "x", "project": "y" }, "context": context(json!({ "transport": "cli" }), "full") }));
    let (reply, asked) = cli("memory_query");
    assert_eq!(reply["content"][0]["text"], json!({ "query": "x" }).to_string());
    assert_eq!(asked.last().unwrap().1["folder"], "/projeto");
    let failed = cli("memory_status").0;
    assert_eq!((&failed["isError"], &failed["content"][0]["text"]), (&json!(true), &json!("Mcp error: page x not found")), "sem o log da CLI");
}

#[test]
fn quem_so_le_nao_grava_e_sem_pasta_nao_ha_projeto() {
    let refused = |name: &str, context: Value| {
        let (reply, asked) = ask("tools/call", json!({ "name": name, "arguments": {}, "context": context }));
        assert_eq!((reply["isError"] == true, asked.len()), (true, 0), "{reply}");
    };
    refused("memory_write_page", context(json!({}), "read_only"));
    refused("memory_delete_page", context(json!({}), "full"));
    refused("memory_query", json!({ "autonomy": "full" }));
}

#[test]
fn projeto_de_outro_servidor_passa_para_a_cli() {
    let reply = ask_daemon(&OFFICIAL, "tools/call", json!({ "name": "memory_query", "arguments": {}, "context": context(json!({}), "full") }), |method, params| {
        Ok(match method {
            "server/info" => json!({ "url": "https://padrao.exemplo.com" }),
            "cli/run" if params["args"][0] == "doctor" => json!({ "ok": true, "stdout": "{\"server\":\"https://outro\",\"workspace\":\"w\",\"project\":\"p\"}" }),
            "cli/run" if params["args"].as_array().unwrap().len() == 1 => json!({ "ok": true, "stdout": catalog().to_string() }),
            "cli/run" => json!({ "ok": true, "stdout": "pela CLI" }),
            other => panic!("a chamada não pode ir ao servidor: {other}"),
        })
    });
    assert_eq!(reply["content"][0]["text"], "pela CLI");
}

#[test]
fn o_teste_da_conexao_diz_por_onde_fala_e_o_que_falta() {
    assert_eq!(ask("account/test", json!({ "config": {} })).0["note"], "Servidor MCP em http://127.0.0.1:49374");
    let missing = ask_daemon(&OFFICIAL, "account/test", json!({}), |_, _| Err((codes::NOT_CONFIGURED, "não instalado")));
    assert_eq!(missing["error"], json!({ "code": codes::NOT_CONFIGURED, "message": "servidor: não instalado / CLI: não instalado" }));
}

#[test]
fn o_servidor_sai_da_instalacao_do_usuario() {
    let resolve = |config: Option<&str>, vars: &[(&str, &str)]| {
        let env = |name: &str| vars.iter().find(|(key, _)| *key == name).map(|(_, value)| (*value).to_owned());
        let read = |path: &Path| match path.strip_prefix("/home/ana/.local/share/ai-memory").ok()?.to_str()? {
            "config.toml" => config.map(str::to_owned),
            "auth-token" => Some("do-arquivo\n".into()),
            _ => None,
        };
        server(&Map::new(), &Machine { env: &env, home: Some(PathBuf::from("/home/ana")), read: &read }).map(|s| (s.url, s.token))
    };
    let ok = |url: &str, token: &str| Ok((url.to_owned(), token.to_owned()));
    assert_eq!(resolve(Some(""), &[]), ok("http://127.0.0.1:49374", "do-arquivo"));
    assert_eq!(resolve(Some("server_url = \"https://m.exemplo.com/\"\n[auth]\nbearer_token = \"t\""), &[]), ok("https://m.exemplo.com", "t"));
    assert_eq!(resolve(Some(""), &[("AI_MEMORY_BIND", "127.0.0.1:1"), ("AI_MEMORY_AUTH_TOKEN", "env")]), ok("http://127.0.0.1:1", "env"));
    // Escutar em todas as interfaces não faz dele um servidor de fora.
    assert_eq!(resolve(Some("bind = \"0.0.0.0:49374\""), &[]), ok("http://127.0.0.1:49374", "do-arquivo"));
    assert_eq!(resolve(Some("bind = \"[::]:1\""), &[]), ok("http://[::1]:1", "do-arquivo"));
    assert!(resolve(Some("bind = \"10.0.0.0:1\""), &[]).is_err());
    assert!(resolve(Some("server_url = \"http://m.exemplo.com\""), &[]).unwrap_err().contains("https://"), "o token não sai sem TLS");
    assert!(resolve(None, &[]).unwrap_err().contains("ai-memory setup"));
}
