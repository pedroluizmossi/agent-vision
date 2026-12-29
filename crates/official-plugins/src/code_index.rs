//! O plugin do code-index, o índice de código e documentação que roda num servidor próprio (outro projeto).
//!
//! Oferece as buscas do índice aos agents, pelo MCP do servidor ou pela CLI ([`crate::local`]), e a visão do projeto
//! (`code/overview`): cartão, arquivos centrais, documentação ligada, quem usa e vulnerabilidades.
//!
//! - **Login:** o mesmo do `code-index login`, com a regra da CLI dele ([`server`]): o token do arquivo só vale para a URL gravada
//!   com ele. O acesso é só de leitura (`search:read`).
//! - **Projeto → repo:** pelo remote do git, comparado com a `source` de cada repo do índice (o daemon lê os endereços, em
//!   `remotes/parse`); sem `source` reconhecível, pelo nome (`dono__repo` ou `repo`).
//! - **A CLI aceita só as consultas de [`arguments`]**, com o que o agent escreveu depois do `--`: nunca vira comando nem opção.

use std::path::{Path, PathBuf};

use av_plugin_sdk::{Context, Error, Plugin, codes};
use serde_json::{Map, Value, json};

use crate::local::{self, Choice, Choices, Transport};
use crate::{Cli, Input, Machine, Official, Output, Server, invalid, segment, tool, tool_error};

pub const OFFICIAL: Official = Official {
    manifest: include_str!("../code-index/plugin.toml"),
    schema: include_str!("../code-index/settings.schema.json"),
    cli: Some(Cli { binary: "code-index", env_var: "CODE_INDEX_BIN", version_args: &["--version"], login: "code-index login" }),
    auth: |_, _| Vec::new(),
    account: |host, _| host.to_owned(),
    refused: |_| false,
    git_helper: |_, _| None,
    server: Some(server),
    runs_cli: true,
    runs_process: false,
    key: None,
    run,
};

fn run(input: Input, output: Output) -> std::io::Result<()> {
    av_plugin_sdk::run_with(CodeIndex::default(), input, output)
}

/// Itens por lista da visão do projeto. O core corta de novo o que passar do teto dele.
const ITEMS: usize = 10;

// ------------------------------------------------------------------ o login

#[derive(Debug, Default, PartialEq, Eq)]
struct Saved {
    url: Option<String>,
    token: Option<String>,
}

/// Lê `url` e `token` do arquivo do `code-index login`.
fn saved(text: &str) -> Saved {
    let table: toml::Table = toml::from_str(text).unwrap_or_default();
    let get = |key: &str| table.get(key)?.as_str().map(str::trim).filter(|value| !value.is_empty()).map(str::to_owned);
    Saved { url: get("url"), token: get("token") }
}

fn trimmed(url: &str) -> &str {
    url.trim().trim_end_matches('/')
}

fn server(config: &Map<String, Value>, machine: &Machine) -> Result<Server, String> {
    let env = |name: &str| (machine.env)(name).filter(|value| !value.trim().is_empty());
    let path = env("CODE_INDEX_CREDENTIALS").map(PathBuf::from).or_else(|| {
        let base = env("XDG_CONFIG_HOME").map(PathBuf::from).or_else(|| Some(machine.home.as_ref()?.join(".config")))?;
        Some(base.join("code-index").join("credentials.toml"))
    });
    let file = path.as_deref().and_then(|path: &Path| (machine.read)(path)).map(|text| saved(&text)).unwrap_or_default();
    let written = config.get("url").and_then(Value::as_str).filter(|url| !url.trim().is_empty()).map(str::to_owned);
    let url = written.or_else(|| env("CODE_INDEX_URL")).or_else(|| file.url.clone())
        .ok_or("sem servidor: rode `code-index login --url URL` ou informe a URL")?;
    let url = trimmed(&url).to_owned();
    let same_server = file.url.as_deref().is_some_and(|known| trimmed(known) == url);
    let token = env("CODE_INDEX_TOKEN").or_else(|| file.token.filter(|_| same_server))
        .ok_or_else(|| format!("sem token para {url}: rode `code-index login --url {url}`"))?;
    Ok(Server { url, token: token.trim().to_owned() })
}

fn get(ctx: &Context, config: &Map<String, Value>, path: &str) -> Result<Value, Error> {
    let (status, body) = local::rest(ctx, config, path)?;
    let detail = || body["detail"].as_str().or(body["error"].as_str()).map(|text| format!(": {}", text.chars().take(300).collect::<String>()));
    match status {
        200..=299 if body.is_null() => Err(Error::new("o code-index devolveu uma resposta que não é JSON")),
        200..=299 => Ok(body),
        401 => Err(Error::new("o code-index recusou o token: rode `code-index login` de novo")),
        403 => Err(Error::new("o token do code-index não tem permissão de leitura (search:read)")),
        404 => Err(Error::with_code(codes::NOT_FOUND, "o índice não tem isso")),
        _ => Err(Error::new(format!("o code-index respondeu {status}{}", detail().unwrap_or_default()))),
    }
}

// ------------------------------------------------------------- ferramentas

fn cli_tools() -> Vec<Value> {
    let query = |name: &str, description: &str, field: &str| {
        let mut properties = json!({ "repo": { "type": "string", "description": "Só neste repositório." } });
        properties[field] = json!({ "type": "string" });
        tool(name, description, true, properties, &[field])
    };
    vec![
        query("search_code", "Busca código e documentação.", "query"),
        query("find_symbol", "Localiza a declaração de um símbolo.", "name"),
        query("grep", "Busca texto literal no índice.", "pattern"),
        query("find_callers", "Quem chama o símbolo.", "target"),
        query("find_callees", "O que o símbolo chama.", "target"),
        query("find_implementations", "Implementações e tipos-base.", "target"),
    ]
}

/// O argv da CLI para uma ferramenta.
fn arguments(name: &str, args: &Value) -> Result<Vec<String>, Error> {
    let (command, key): (&[&str], _) = match name {
        "search_code" => (&["search"], "query"),
        "find_symbol" => (&["symbol"], "name"),
        "grep" => (&["grep"], "pattern"),
        "find_callers" => (&["graph", "callers"], "target"),
        "find_callees" => (&["graph", "callees"], "target"),
        "find_implementations" => (&["graph", "impls"], "target"),
        _ => return Err(invalid("a CLI do code-index não oferece essa ferramenta")),
    };
    let mut out: Vec<String> = command.iter().map(|part| (*part).to_owned()).collect();
    out.push("--json".into());
    if let Some(repo) = args["repo"].as_str() {
        out.push(format!("--repo={repo}"));
    }
    out.push("--".into());
    out.push(crate::required(args, key)?.to_owned());
    Ok(out)
}

// -------------------------------------------------------- a visão do projeto

/// O nome e o dono do repositório, quando o dono é uma palavra só (o índice usa `dono__repo`).
fn repo_of(remote: &Value) -> (&str, Option<&str>) {
    (remote["repo"].as_str().unwrap_or_default(), remote["owner"].as_str().filter(|owner| !owner.is_empty() && !owner.contains('/')))
}

fn same_place(a: &Value, b: &Value) -> bool {
    ["provider", "host", "owner", "repo"].iter().all(|key| match (a[key].as_str(), b[key].as_str()) {
        (Some(a), Some(b)) => a.to_lowercase() == b.to_lowercase(),
        _ => false,
    })
}

/// O repo do índice que corresponde ao remote. `sources`: o endereço de cada um, já lido pelo daemon.
fn matching<'a>(rows: &'a [Value], sources: &[Value], remote: &Value) -> Option<&'a Value> {
    let code = || rows.iter().enumerate().filter(|(_, row)| row["kind"] != "docs");
    let by_source = code().find(|(at, _)| sources.get(*at).is_some_and(|source| same_place(source, remote)));
    let (repo, owner) = repo_of(remote);
    let prefixed = owner.map(|owner| format!("{owner}__{repo}"));
    let named = |row: &Value| row["name"].as_str().is_some_and(|name| {
        name.eq_ignore_ascii_case(repo) || prefixed.as_deref().is_some_and(|prefixed| name.eq_ignore_ascii_case(prefixed))
    });
    by_source.or_else(|| code().find(|(_, row)| named(row))).map(|(_, row)| row)
}

fn find(ctx: &Context, config: &Map<String, Value>, remote: &Value) -> Result<Option<Value>, Error> {
    let (repo, owner) = repo_of(remote);
    let by_name = format!("/api/v1/repos?name={}", segment(repo));
    let mut paths = vec![by_name.clone()];
    if let Some(owner) = owner {
        // Repo avulso ou org com outro nome: a segunda tentativa é só pelo nome.
        paths.insert(0, format!("{by_name}&org={}", segment(owner)));
    }
    for path in paths {
        let rows = get(ctx, config, &path)?;
        let rows = rows.as_array().map(Vec::as_slice).unwrap_or_default();
        let urls: Vec<&str> = rows.iter().map(|row| row["source"].as_str().unwrap_or_default()).collect();
        let sources = ctx.request("remotes/parse", json!({ "urls": urls }))?;
        if let Some(found) = matching(rows, sources["remotes"].as_array().map(Vec::as_slice).unwrap_or_default(), remote) {
            return Ok(Some(found.clone()));
        }
    }
    Ok(None)
}

/// `dono__repo` vira `repo`.
fn short_name(name: &str) -> &str {
    name.split_once("__").map_or(name, |(_, repo)| repo)
}

fn list(value: &Value) -> &[Value] {
    value.as_array().map(Vec::as_slice).unwrap_or_default()
}

struct Sections {
    card: Value,
    central: Value,
    docs: Value,
    deps: Value,
}

fn dependent(name: &str, libs: &Value) -> Value {
    let owner = name.split_once("__").map(|(owner, _)| owner);
    json!({ "name": name, "display_name": short_name(name), "owner": owner, "repo": short_name(name), "libs": libs })
}

/// A visão no formato do contrato (`docs/referencia/provedores.md`).
fn overview(server: &str, repo: &Value, s: &Sections, partial: &[&str]) -> Value {
    let name = repo["name"].as_str().unwrap_or_default();
    let org = repo["org"].as_str().map(|org| format!("{org}__"));
    let card = &s.card["card"];
    let first = |a: &Value, b: &Value| if a.as_str().is_some_and(|text| !text.trim().is_empty()) { a.clone() } else { b.clone() };

    let is_api = |doc: &&Value| doc["doc_repo"].as_str().is_some_and(|repo| repo.starts_with("docs__openapi"));
    let api_pages = list(&s.docs).iter().filter(is_api).count();
    let mut seen = std::collections::HashSet::new();
    let docs: Vec<Value> = list(&s.docs).iter().filter(|doc| !is_api(doc)).filter_map(|doc| {
        let title = first(&doc["title"], &doc["path"]);
        let key = doc["url"].as_str().or(title.as_str())?.to_owned();
        seen.insert(key).then(|| json!({ "title": title, "url": doc["url"] }))
    }).take(ITEMS).collect();

    // Quem usa: do Dependency-Track (com as versões); sem ele, do cartão (só o nome).
    let mut used_by: Vec<Value> = Vec::new();
    let from_deps = list(&s.deps["used_by"]).iter().map(|row| (&row["repo"], &row["libs"]));
    let from_card = list(&s.card["related"]).iter().filter(|row| row["direction"] == "used_by").map(|row| (&row["repo"], &Value::Null));
    for (repo, libs) in from_deps.chain(from_card) {
        if let Some(repo) = repo.as_str().filter(|repo| !used_by.iter().any(|known| known["name"] == *repo)) {
            used_by.push(dependent(repo, if libs.is_array() { libs } else { const { &Value::Array(Vec::new()) } }));
        }
    }
    let total = s.card["related_totals"]["used_by"].as_u64().unwrap_or_default().max(used_by.len() as u64);
    // Os que estão atrás da última versão primeiro: são os que pedem ação.
    used_by.sort_by_key(|row| !list(&row["libs"]).iter().any(|lib| lib["behind"] == true));
    used_by.truncate(ITEMS);

    let outdated: Vec<Value> = list(&s.deps["uses"]).iter().flat_map(|row| {
        let repo = short_name(row["repo"].as_str().unwrap_or_default());
        list(&row["libs"]).iter().filter(|lib| lib["behind"] == true).map(move |lib| {
            let mut lib = lib.clone();
            lib["repo"] = json!(repo);
            lib
        })
    }).take(ITEMS).collect();

    let (metrics, vulnerable) = (&s.deps["metrics"], list(&s.deps["vulnerable"]));
    let vulnerabilities = (s.deps["configured"] != false && (!metrics.is_null() || !vulnerable.is_empty())).then(|| {
        let libs: Vec<Value> = vulnerable.iter().take(ITEMS).map(|lib| {
            let ids: Vec<&Value> = list(&lib["vulns"]).iter().map(|v| &v["id"]).take(ITEMS).collect();
            json!({ "lib": lib["lib"], "version": lib["version"], "worst": lib["worst"], "ids": ids })
        }).collect();
        json!({
            "critical": metrics["critical"], "high": metrics["high"], "medium": metrics["medium"], "low": metrics["low"],
            "stale": s.deps["stale"], "fetched_at": s.deps["fetched_at"], "project_url": s.deps["project_url"], "libs": libs,
        })
    });

    json!({
        "server": server,
        "repo": {
            "name": name,
            "display_name": org.and_then(|org| name.strip_prefix(&org)).unwrap_or(name),
            "status": repo["status"], "language": repo["language"], "layer": repo["layer"], "owners": repo["owners"],
            "summary": first(&repo["summary"], &card["summary"]), "tags": repo["tags"],
            "card_stale": repo["card_stale"] == true || s.card["stale"] == true,
            "commit": first(&s.card["commit"], &repo["commit"]),
            "indexed_at": repo["indexed_at"], "default_branch": repo["default_branch"], "files": repo["files"],
        },
        "entrypoints": card["entrypoints"],
        "central_files": list(&s.central["files"]).iter().take(ITEMS).map(|file| json!({
            "path": file["path"], "callers": file["callers"], "files": file["files"],
            "symbol": file["top"]["name"], "line": file["top"]["line"],
        })).collect::<Vec<_>>(),
        "docs": docs, "docs_total": list(&s.docs).len() - api_pages, "api_pages": api_pages,
        "uses": s.card["related_totals"]["uses"], "used_by": used_by, "used_by_total": total,
        "outdated": outdated, "vulnerabilities": vulnerabilities, "partial": partial,
    })
}

fn project(ctx: &Context, config: &Map<String, Value>, remote: &Value) -> Result<Value, Error> {
    if local::transports(config) == [Transport::Cli] {
        return Err(Error::with_code(codes::DISABLED, "a visão do projeto precisa do servidor do code-index"));
    }
    let server = local::server_url(ctx, config)?;
    let Some(repo) = find(ctx, config, remote)?.filter(|repo| repo["status"] == "indexed" || !repo["commit"].is_null()) else {
        return Ok(json!({ "overview": null }));
    };
    let base = format!("/api/v1/repos/{}", segment(repo["name"].as_str().unwrap_or_default()));
    let paths = [("card", "card".to_owned()), ("central_files", format!("central-files?limit={ITEMS}")), ("docs", "docs".into()), ("vulnerabilities", "dependencies".into())];
    let ask = |path: &str| get(ctx, config, &format!("{base}/{path}"));
    let answers: Vec<_> = std::thread::scope(|scope| {
        let ask = &ask;
        let asked: Vec<_> = paths.iter().map(|(_, path)| scope.spawn(move || ask(path))).collect();
        asked.into_iter().map(|reply| reply.join().unwrap_or_else(|_| Err(Error::new("a consulta parou")))).collect()
    });
    let mut partial = Vec::new();
    let mut parts = paths.iter().zip(answers).map(|((section, _), reply)| match reply {
        Ok(value) => value,
        // O índice não tem essa parte para o repo (sem cartão, sem grafo): não é falha.
        Err(e) if e.code == codes::NOT_FOUND => Value::Null,
        Err(e) => {
            ctx.warn(format!("{section}: {}", e.message));
            partial.push(*section);
            Value::Null
        }
    });
    let mut next = || parts.next().unwrap_or_default();
    let sections = Sections { card: next(), central: next(), docs: next(), deps: next() };
    drop(parts);
    Ok(json!({ "overview": overview(&server, &repo, &sections, &partial) }))
}

// ------------------------------------------------------------------ pedidos

#[derive(Default)]
struct CodeIndex {
    choices: Choices,
}

impl CodeIndex {
    fn choice(&self, ctx: &Context, config: &Map<String, Value>) -> Result<Choice, Error> {
        self.choices.get(config, None, |transport, deadline| {
            let (tools, instructions) = match transport {
                Transport::Server => {
                    let (mut tools, instructions) = local::server_tools(ctx, config, deadline)?;
                    // O token só lê: nada ali grava, mesmo sem o servidor dizer.
                    tools.iter_mut().filter(|tool| tool.is_object()).for_each(|tool| tool["annotations"] = json!({ "readOnlyHint": true }));
                    (tools, instructions)
                }
                Transport::Cli => {
                    local::cli(ctx, &["--help"], None, Some(deadline))?;
                    (cli_tools(), None)
                }
            };
            Ok(Choice { transport, tools, instructions, scope: None })
        })
    }

    fn call(&self, ctx: &Context, config: &Map<String, Value>, params: &Value) -> Result<Value, Error> {
        let name = params["name"].as_str().unwrap_or_default();
        let choice = self.choice(ctx, config)?;
        if !choice.tools.iter().any(|tool| tool["name"] == name) {
            return Err(invalid("ferramenta desconhecida"));
        }
        match choice.transport {
            Transport::Server => local::server_call(ctx, config, name, params["arguments"].clone()),
            Transport::Cli => {
                let args = arguments(name, &params["arguments"])?;
                // Na pasta do usuário: a CLI não carrega nada do repositório.
                let text = local::cli(ctx, &args.iter().map(String::as_str).collect::<Vec<_>>(), None, None)?;
                Ok(json!({ "content": [{ "type": "text", "text": text }], "isError": false }))
            }
        }
    }

    fn test(&self, ctx: &Context, config: &Map<String, Value>) -> Result<Value, Error> {
        self.choices.clear();
        local::first(config, |transport, deadline| match transport {
            Transport::Server => {
                let me = get(ctx, config, "/api/v1/me")?;
                if !list(&me["scopes"]).iter().any(|scope| scope == "search:read" || scope == "admin") {
                    return Err(Error::new("o token do code-index não tem permissão de leitura (search:read)"));
                }
                let url = local::server_url(ctx, config)?;
                let open = url.starts_with("http://") && !local::is_loopback(&url);
                let warning = if open { ", sem criptografia: o token vai em claro" } else { "" };
                Ok(json!({ "account": me["subject"], "note": format!("{url}{warning}") }))
            }
            Transport::Cli => {
                local::cli(ctx, &["--help"], None, Some(deadline))?;
                Ok(json!({ "account": null, "note": "CLI" }))
            }
        })
    }
}

impl Plugin for CodeIndex {
    fn extension(&self, ctx: &Context, method: &str, params: &Value) -> Option<Result<Value, Error>> {
        let config = |value: &Value| value["config"].as_object().cloned().unwrap_or_else(|| ctx.config());
        Some(match method {
            "tools/list" => self.choice(ctx, &config(&params["context"]))
                .map(|choice| json!({ "tools": choice.tools, "instructions": choice.instructions })),
            "tools/call" => match self.call(ctx, &config(&params["context"]), params) {
                Err(e) if e.code > 0 => Ok(tool_error(&e.message)),
                reply => reply,
            },
            "code/overview" => project(ctx, &config(params), &params["project"]["remote"]),
            "account/test" => self.test(ctx, &config(params)),
            _ => Err(Error::method_not_found(method)),
        })
    }

    fn config_changed(&self, _ctx: &Context, _config: &Map<String, Value>) {
        self.choices.clear();
    }
}

#[cfg(test)]
mod tests;
