//! O plugin do Artificial Analysis: benchmarks e preços de modelos, pela API v2 e com a chave do próprio usuário.
//!
//! - **Só responde a `models/list`.** Quem decide quando consultar é o usuário, e quem guarda o resultado é o daemon.
//! - **Uma página por pedido:** `cursor` é o número da página seguinte, e `page` é o único parâmetro que a API aceita.
//! - A chave fica no chaveiro e é posta pelo daemon ([`Auth::Key`]). A cota sai dos cabeçalhos do manifesto (`[rate_limit]`).
//! - **Licença:** os dados são do Artificial Analysis. Nunca embuta uma cópia deles no código ou no repositório.

use av_plugin_sdk::{Context, Error, HttpRequest, Plugin, codes};
use serde_json::{Map, Value, json};

use crate::{Auth, Input, Official, Output};

const HOST: &str = "artificialanalysis.ai";

pub const OFFICIAL: Official = Official {
    manifest: include_str!("../artificial-analysis/plugin.toml"),
    schema: include_str!("../artificial-analysis/settings.schema.json"),
    cli: None,
    auth: |host, _| if host == HOST { vec![Auth::Key { header: "x-api-key" }] } else { Vec::new() },
    account: |host, _| host.to_owned(),
    refused: |status| status == 401,
    git_helper: |_, _| None,
    server: None,
    runs_cli: false,
    runs_process: false,
    key: Some(HOST),
    run,
};

fn run(input: Input, output: Output) -> std::io::Result<()> {
    av_plugin_sdk::run_with(ArtificialAnalysis, input, output)
}

struct ArtificialAnalysis;

fn list(ctx: &Context, params: &Value) -> Result<Value, Error> {
    let config = params["config"].as_object().cloned().unwrap_or_else(|| ctx.config());
    let pro = config.get("tier").and_then(Value::as_str) == Some("pro");
    let page = params["cursor"].as_str().and_then(|c| c.parse::<u32>().ok()).unwrap_or(1).max(1);
    let path = if pro { "/language/models" } else { "/language/models/free" };
    let reply = ctx.http(&HttpRequest::new("GET", format!("https://{HOST}/api/v2{path}?page={page}")))?;
    let refused = |message: &str| Err(Error::new(message));
    match reply.status {
        200..=299 => {}
        403 if pro => return refused("esta chave não alcança o plano Pro (HTTP 403): escolha o plano gratuito ou use uma chave Pro"),
        401 | 403 => return refused("a chave foi recusada: confira a chave ou o plano escolhido"),
        429 => return refused("o limite diário da API acabou: tente mais tarde"),
        status => return Err(Error::new(format!("o serviço respondeu HTTP {status}"))),
    }
    read(&reply.json(), page)
}

fn number(value: &Value, positive: bool) -> Value {
    let found = value.as_f64().filter(|v| v.is_finite() && (*v > 0.0 || !positive && *v == 0.0));
    json!(found)
}

/// O primeiro que veio.
fn first(options: [Value; 2]) -> Value {
    let [a, b] = options;
    if a.is_null() { b } else { a }
}

/// Uma página da API no formato do contrato. Quem confere os textos e os tetos é o daemon.
fn read(payload: &Value, page: u32) -> Result<Value, Error> {
    let items = payload["data"].as_array().ok_or_else(|| Error::with_code(codes::PLUGIN_ERROR, "resposta fora do formato: falta `data`"))?;
    let pages = &payload["pagination"];
    let more = pages["has_more"].as_bool().unwrap_or_else(|| match (pages["page"].as_u64(), pages["total_pages"].as_u64()) {
        (Some(page), Some(total)) => page < total,
        _ => false,
    });
    if items.is_empty() && more {
        return Err(Error::new("a API devolveu uma página vazia dizendo que há mais"));
    }
    let models: Vec<Value> = items.iter().map(model).collect();
    Ok(json!({ "models": models, "next_cursor": more.then(|| (page + 1).to_string()) }))
}

fn model(item: &Value) -> Value {
    let index = |key: &str| number(&item["evaluations"][format!("artificial_analysis_{key}_index")], false);
    // `performance` (medianas) vem todo nulo a partir de 10/12/2026: `performance_v3` é a fonte.
    let speed = |mean: &str, median: &str, positive: bool| {
        first([number(&item["performance_v3"][mean], positive), number(&item["performance"][median], positive)])
    };
    let price = |key: &str| number(&item["pricing"][format!("price_1m_{key}_tokens")], false);
    let cost = &item["artificial_analysis_intelligence_index_cost"];
    let mut out = Map::new();
    let creator = &item["model_creator"];
    for (key, value) in [
        ("id", item["id"].clone()),
        ("slug", item["slug"].clone()),
        ("name", item["name"].clone()),
        ("creator", first([creator["name"].clone(), creator["slug"].clone()])),
        ("release_date", item["release_date"].clone()),
        ("intelligence_index", index("intelligence")),
        ("engineering_index", index("engineering")),
        ("finance_index", index("finance_and_accounting")),
        ("legal_index", index("legal")),
        ("healthcare_index", index("healthcare_and_medical")),
        ("strategy_index", index("strategy_and_ops")),
        ("economics_index", index("economics")),
        ("index_cost_usd", number(&cost["total_cost"], true)),
        ("index_cost_per_task_usd", number(&cost["cost_per_task"]["total_cost"], true)),
        ("tokens_per_second", speed("mean_output_tokens_per_second", "median_output_tokens_per_second", true)),
        ("ttft_seconds", speed("mean_time_to_first_token_seconds", "median_time_to_first_token_seconds", false)),
        ("ttfa_seconds", speed("mean_time_to_first_answer_token_seconds", "median_time_to_first_answer_token_seconds", false)),
        ("price", json!({ "input": price("input"), "output": price("output"), "cached": price("cache_hit"), "cache_write": price("cache_write") })),
    ] {
        if !value.is_null() {
            out.insert(key.into(), value);
        }
    }
    Value::Object(out)
}

impl Plugin for ArtificialAnalysis {
    fn extension(&self, ctx: &Context, method: &str, params: &Value) -> Option<Result<Value, Error>> {
        (method == "models/list").then(|| list(ctx, params))
    }
}

#[cfg(test)]
mod tests;
