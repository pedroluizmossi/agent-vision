use std::sync::Mutex;

use serde_json::{Value, json};

use super::*;
use crate::testing::ask_daemon;

fn remote(owner: &str, repo: &str) -> Value {
    json!({ "provider": "github", "host": "github.com", "owner": owner, "repo": repo })
}

fn sample_repo() -> Value {
    json!({
        "name": "acme__pedidos", "org": "acme", "status": "indexed", "language": "Java", "kind": "code",
        "source": "https://github.com/acme/pedidos.git", "commit": "abc1234", "indexed_at": "2026-11-27T01:00:00+00:00",
        "files": 215, "summary": null, "tags": ["pedidos"], "card_stale": false, "owners": ["vendas/pedidos"],
        "layer": "backend", "default_branch": "main"
    })
}

fn sample_card() -> Value {
    json!({
        "commit": "abc1234def", "stale": true,
        "card": { "summary": "Serviço de pedidos.", "entrypoints": ["pedidos.sdl", "src/Main.java"] },
        "related": [
            { "repo": "acme__app-frontend", "direction": "used_by" },
            { "repo": "acme__app-frontend", "direction": "card" },
            { "repo": "acme__auditoria", "direction": "uses" }
        ],
        "related_totals": { "uses": 12, "used_by": 1 }
    })
}

fn sample_deps() -> Value {
    json!({
        "configured": true, "stale": true, "fetched_at": "2026-11-26T04:53:55+00:00",
        "project_url": "https://dt.exemplo.com/projects/1",
        "metrics": { "critical": 0, "high": 4, "medium": 3, "low": 0 },
        "vulnerable": [{ "lib": "commons-io:commons-io", "version": "2.5", "worst": "HIGH",
            "vulns": [{ "id": "CVE-2024-47554" }, { "id": "CVE-2021-29425" }] }],
        "uses": [
            { "repo": "acme__auditoria", "libs": [
                { "lib": "br.acme:auditoria", "version": "1.3.0", "latest": "1.3.11", "behind": true, "path": "pom.xml", "line": 8 },
                { "lib": "br.acme:auditoria-client", "version": "2.0.0", "latest": "2.0.0", "behind": false }
            ] }
        ],
        "used_by": [
            { "repo": "acme__app-backend", "libs": [{ "lib": "br.acme:pedidos-client", "version": "1.6.1", "latest": "1.6.2", "behind": true, "path": "pom.xml", "line": 12 }] }
        ]
    })
}

/// O servidor do índice com um repo só: `docs` falha e as dependências não existem.
fn index(params: Value, remote_of_source: Value) -> (Value, Vec<String>) {
    let paths = Mutex::new(Vec::new());
    let reply = ask_daemon(&OFFICIAL, "code/overview", params, |method, params| {
        let answer = |status: u16, body: Value| Ok(json!({ "status": status, "text": body.to_string() }));
        match method {
            "server/info" => Ok(json!({ "url": "https://indice" })),
            "remotes/parse" => Ok(json!({ "remotes": params["urls"].as_array().unwrap().iter().map(|_| remote_of_source.clone()).collect::<Vec<_>>() })),
            "server/request" => {
                let path = params["path"].as_str().unwrap().to_owned();
                paths.lock().unwrap().push(path.clone());
                match path.trim_start_matches("/api/v1/repos") {
                    "?name=pedidos&org=acme" | "?name=pedidos" => answer(200, json!([sample_repo()])),
                    "/acme__pedidos/card" => answer(200, sample_card()),
                    "/acme__pedidos/central-files?limit=10" => answer(200, json!({ "files": [] })),
                    "/acme__pedidos/docs" => answer(500, json!({ "detail": "falhou" })),
                    "/acme__pedidos/dependencies" => answer(404, json!({ "detail": "sem dados" })),
                    _ => answer(200, json!([])),
                }
            }
            other => panic!("{other}"),
        }
    });
    (reply, paths.into_inner().unwrap())
}

#[test]
fn a_visao_junta_as_secoes_e_diz_a_que_faltou() {
    let project = json!({ "remote": remote("acme", "pedidos") });
    let (reply, paths) = index(json!({ "project": project, "config": {} }), remote("ACME", "Pedidos"));
    let found = &reply["overview"];
    assert_eq!((&found["repo"]["name"], &found["server"]), (&json!("acme__pedidos"), &json!("https://indice")), "{reply}");
    // 404 (sem dependências) não é falha; 500 (docs) entra em `partial`.
    assert_eq!((&found["partial"], &found["vulnerabilities"]), (&json!(["docs"]), &Value::Null));
    assert_eq!(paths[0], "/api/v1/repos?name=pedidos&org=acme");

    let other = json!({ "remote": remote("acme", "outro") });
    assert_eq!(index(json!({ "project": other, "config": {} }), Value::Null).0, json!({ "overview": null }));
    let cli = index(json!({ "project": project, "config": { "transport": "cli" } }), Value::Null).0;
    assert_eq!(cli["error"]["code"], codes::DISABLED, "a CLI não tem a visão do projeto");
}

#[test]
fn acha_o_repo_pela_url_do_git_ou_pelo_nome() {
    let rows = [json!({ "name": "docs__wiki", "kind": "docs" }), json!({ "name": "acme__app-frontend", "kind": "code" }), json!({ "name": "outro-nome", "kind": "code" })];
    let sources = [remote("acme", "app"), remote("acme", "app-frontend"), remote("ACME", "App")];
    let wanted = remote("acme", "app");
    assert_eq!(matching(&rows, &sources, &wanted).unwrap()["name"], "outro-nome", "o espelho da documentação não conta");
    assert!(matching(&rows[..2], &sources[..2], &wanted).is_none());
    let by_name = [json!({ "name": "Acme__app", "kind": "code" })];
    assert!(matching(&by_name, &[Value::Null], &wanted).is_some());
    let azure = json!({ "provider": "azure_devops", "host": "dev.azure.com", "owner": "org/Projeto", "repo": "app" });
    assert!(matching(&by_name, &[Value::Null], &azure).is_none(), "o dono do Azure não é um prefixo");
}

#[test]
fn monta_a_visao_no_formato_do_contrato() {
    let sections = Sections {
        card: sample_card(),
        central: json!({ "files": [{ "path": "src/Pedido.java", "callers": 11, "files": 8, "top": { "name": "Pedido.criar", "line": 14 } }] }),
        docs: json!([
            { "doc_repo": "docs__openapi-vendas", "title": "GET /pedidos", "url": "https://s3/x.yaml" },
            { "doc_repo": "docs__wiki", "title": "Arquitetura", "url": "https://wiki.exemplo.com/pedidos" },
            { "doc_repo": "docs__wiki", "title": "Arquitetura", "url": "https://wiki.exemplo.com/pedidos" },
            { "doc_repo": "docs__wiki", "path": "sem-titulo.md", "url": null }
        ]),
        deps: sample_deps(),
    };
    let o = overview("https://indice", &sample_repo(), &sections, &[]);
    assert_eq!((&o["repo"]["display_name"], &o["repo"]["summary"]), (&json!("pedidos"), &json!("Serviço de pedidos.")));
    assert_eq!((&o["repo"]["commit"], &o["repo"]["card_stale"]), (&json!("abc1234def"), &json!(true)));
    assert_eq!(o["central_files"][0]["symbol"], "Pedido.criar");
    assert_eq!((&o["api_pages"], &o["docs_total"], &o["docs"][1]["title"]), (&json!(1), &json!(3), &json!("sem-titulo.md")));
    // Do Dependency-Track (com a versão, atrás da última vem primeiro) e do cartão (só o nome).
    let names: Vec<_> = o["used_by"].as_array().unwrap().iter().map(|d| d["display_name"].as_str().unwrap()).collect();
    assert_eq!(names, ["app-backend", "app-frontend"]);
    assert_eq!((&o["used_by"][0]["owner"], &o["used_by"][1]["libs"]), (&json!("acme"), &json!([])));
    assert_eq!((&o["uses"], &o["used_by_total"]), (&json!(12), &json!(2)));
    assert_eq!(o["outdated"].as_array().unwrap().len(), 1, "só as que estão atrás");
    assert_eq!((&o["outdated"][0]["repo"], &o["outdated"][0]["latest"]), (&json!("auditoria"), &json!("1.3.11")));
    assert_eq!(o["vulnerabilities"]["libs"][0]["ids"], json!(["CVE-2024-47554", "CVE-2021-29425"]));

    let empty = Sections { card: Value::Null, central: Value::Null, docs: Value::Null, deps: json!({ "configured": false }) };
    let o = overview("https://indice", &sample_repo(), &empty, &["docs"]);
    assert_eq!((&o["vulnerabilities"], &o["partial"], &o["repo"]["commit"]), (&Value::Null, &json!(["docs"]), &json!("abc1234")));
}

#[test]
fn a_cli_nao_aceita_comandos_nem_opcoes_do_agent() {
    let args = json!({ "target": "--help", "repo": "--url=outro", "command": "scan" });
    assert_eq!(arguments("find_callers", &args).unwrap(), ["graph", "callers", "--json", "--repo=--url=outro", "--", "--help"]);
    assert!(arguments("scan", &args).is_err());
    assert!(arguments("search_code", &args).is_err(), "sem a consulta");
}

#[test]
fn sem_servidor_as_buscas_vao_pela_cli_fora_do_repositorio() {
    let asked = Mutex::new(Vec::new());
    let params = json!({ "name": "search_code", "arguments": { "query": "login" }, "context": { "folder": "/projeto", "config": {} } });
    let reply = ask_daemon(&OFFICIAL, "tools/call", params, |method, params| match method {
        "server/tools" => Err((codes::NOT_CONFIGURED, "sem servidor")),
        "cli/run" => {
            asked.lock().unwrap().push((params["args"].clone(), params["folder"].clone()));
            Ok(json!({ "ok": true, "stdout": "achei" }))
        }
        other => panic!("{other}"),
    });
    assert_eq!(reply["content"][0]["text"], "achei");
    assert_eq!(asked.into_inner().unwrap(), [(json!(["--help"]), Value::Null), (json!(["search", "--json", "--", "login"]), Value::Null)]);
}

#[test]
fn as_ferramentas_do_servidor_so_leem_e_as_de_fora_do_catalogo_sao_recusadas() {
    let daemon = |method: &str, params: &Value| Ok(match method {
        "server/tools" => json!({ "tools": [{ "name": "repo_card" }], "instructions": "Comece por repo_card." }),
        "server/call" => json!({ "content": [{ "type": "text", "text": params["name"] }] }),
        other => panic!("{other}"),
    });
    let listed = ask_daemon(&OFFICIAL, "tools/list", json!({ "context": {} }), daemon);
    assert_eq!((&listed["tools"][0]["annotations"]["readOnlyHint"], &listed["instructions"]), (&json!(true), &json!("Comece por repo_card.")));
    let call = |name: &str| ask_daemon(&OFFICIAL, "tools/call", json!({ "name": name, "arguments": {}, "context": {} }), daemon);
    assert_eq!(call("repo_card")["content"][0]["text"], "repo_card");
    assert_eq!(call("outra")["isError"], true);
}

#[test]
fn o_login_segue_a_regra_da_cli_do_code_index() {
    let resolve = |url: &str, file: Option<&str>, vars: &[(&str, &str)]| {
        let env = |name: &str| vars.iter().find(|(key, _)| *key == name).map(|(_, value)| (*value).to_owned());
        let read = |path: &Path| (path == Path::new("/home/ana/.config/code-index/credentials.toml")).then(|| file.map(str::to_owned)).flatten();
        let config = json!({ "url": url }).as_object().unwrap().clone();
        server(&config, &Machine { env: &env, home: Some("/home/ana".into()), read: &read }).map(|s| (s.url, s.token))
    };
    let ok = |url: &str, token: &str| Ok((url.to_owned(), token.to_owned()));
    let file = Some("# credenciais\nurl = \"https://indice.exemplo.com/\"\ntoken = \"cix_a\\\"b\" # fim\n");
    assert_eq!(resolve("", file, &[]), ok("https://indice.exemplo.com", "cix_a\"b"));
    // Outra URL na configuração: o token do arquivo não vale para ela.
    assert!(resolve("https://outro.exemplo.com", file, &[]).unwrap_err().contains("code-index login --url https://outro.exemplo.com"));
    // O ambiente vence o arquivo, como na CLI.
    let vars = [("CODE_INDEX_URL", "http://10.0.0.5:8765"), ("CODE_INDEX_TOKEN", "cix_env")];
    assert_eq!(resolve("", file, &vars), ok("http://10.0.0.5:8765", "cix_env"));
    assert!(resolve("", None, &[]).unwrap_err().starts_with("sem servidor"));
}

#[test]
fn o_teste_da_conexao_avisa_do_token_sem_leitura_e_do_http_aberto() {
    let test = |scopes: Value| ask_daemon(&OFFICIAL, "account/test", json!({ "config": { "transport": "server" } }), |method, _| Ok(match method {
        "server/info" => json!({ "url": "http://10.0.0.5" }),
        _ => json!({ "status": 200, "text": json!({ "subject": "ana", "scopes": scopes }).to_string() }),
    }));
    let ok = test(json!(["search:read"]));
    assert_eq!(ok["account"], "ana");
    assert!(ok["note"].as_str().unwrap().contains("sem criptografia"));
    assert!(test(json!(["outro"]))["error"]["message"].as_str().unwrap().contains("search:read"));
}
