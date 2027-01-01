//! Benchmarks e preços de modelos, trazidos por um provedor da capacidade `models` (ADR 0071).
//!
//! Este módulo é puro (sem rede): os tipos que o daemon e o app dividem, a conferência do que o provedor devolveu
//! ([`read_models`]) e o casamento entre os IDs das CLIs (`claude`, `codex`, `omp`) e os slugs dele. A consulta e a chave ficam no
//! daemon (`crates/daemon/src/benchmarks.rs`).
//!
//! Licença: os dados pertencem ao serviço e vêm da chave do próprio usuário (BYOK), guardados só no cache local
//! (`settings`, chave [`CACHE_KEY`]). Nunca embuta snapshot desses dados no código ou no repositório.

use std::cmp::Ordering;
use std::collections::HashMap;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::integrations::ProviderId;
use crate::model::ModelPrice;

/// Chave na tabela `settings` que guarda o cache local de [`BenchmarkCache`].
pub const CACHE_KEY: &str = "model_catalog";

/// Métricas de qualidade, velocidade e preço de um modelo.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct ModelBenchmark {
    /// Identificador estável do modelo no serviço (slugs e nomes podem mudar).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// Slug do modelo no serviço (ex.: `claude-opus-5-5`).
    pub slug: String,
    /// Nome de exibição; o esforço vem aqui (`GLM-5.3 (Max)`).
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub creator: Option<String>,
    /// Data de lançamento (`AAAA-MM-DD`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub release_date: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub intelligence_index: Option<f64>,
    /// Índices por domínio.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub engineering_index: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finance_index: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub legal_index: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub healthcare_index: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strategy_index: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub economics_index: Option<f64>,
    /// Custo em dólares para rodar o índice de inteligência inteiro: já embute quantos tokens o
    /// modelo gasta, então compara modelos melhor que o preço por token.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub index_cost_usd: Option<f64>,
    /// Custo médio por tarefa do índice de inteligência, em dólares.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub index_cost_per_task_usd: Option<f64>,
    /// Tokens de saída por segundo.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tokens_per_second: Option<f64>,
    /// Latência até o primeiro token, em segundos.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ttft_seconds: Option<f64>,
    /// Latência até o primeiro token da resposta, contando o raciocínio, em segundos.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ttfa_seconds: Option<f64>,
    /// Preço por milhão de tokens em dólares, quando o serviço informa valores maiores que zero.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub price: Option<ModelPrice>,
}

/// O que a última consulta trouxe.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct BenchmarkCache {
    pub fetched_at: DateTime<Utc>,
    /// De quem são os dados.
    pub provider: ProviderId,
    /// A configuração do provedor na consulta: com outra (outro plano), o cache conta como vencido.
    #[serde(default)]
    pub config: String,
    pub models: Vec<ModelBenchmark>,
    /// A consulta parou no teto de páginas com mais resultados no serviço.
    #[serde(default)]
    pub truncated: bool,
}

fn non_neg_f64(value: Option<&Value>) -> Option<f64> {
    value.and_then(Value::as_f64).filter(|v| v.is_finite() && *v >= 0.0)
}

fn pos_f64(value: Option<&Value>) -> Option<f64> {
    value.and_then(Value::as_f64).filter(|v| v.is_finite() && *v > 0.0)
}

fn is_iso_date(text: &str) -> bool {
    let b = text.as_bytes();
    b.len() == 10 && b.iter().enumerate().all(|(i, c)| if i == 4 || i == 7 { *c == b'-' } else { c.is_ascii_digit() })
}

fn clean_text(value: Option<&Value>, max_chars: usize) -> Option<String> {
    let text = value.and_then(Value::as_str)?.trim();
    if text.is_empty() || text.chars().any(char::is_control) {
        return None;
    }
    Some(text.chars().take(max_chars).collect())
}

/// Os modelos de uma resposta `models/list`. É entrada externa: o item sem slug ou nome, o número inválido e o preço zerado
/// ficam de fora.
pub fn read_models(reply: &Value) -> Vec<ModelBenchmark> {
    reply["models"].as_array().into_iter().flatten().filter_map(read_model).collect()
}

fn read_model(item: &Value) -> Option<ModelBenchmark> {
    let index = |key: &str| non_neg_f64(item.get(key));
    let price = &item["price"];
    let price = match (non_neg_f64(price.get("input")), non_neg_f64(price.get("output"))) {
        (Some(input), Some(output)) if input > 0.0 || output > 0.0 => Some(ModelPrice {
            input,
            output,
            cached: non_neg_f64(price.get("cached")),
            cache_write: non_neg_f64(price.get("cache_write")),
        }),
        _ => None,
    };
    Some(ModelBenchmark {
        id: clean_text(item.get("id"), 80),
        slug: clean_text(item.get("slug"), 160)?,
        name: clean_text(item.get("name"), 200)?,
        creator: clean_text(item.get("creator"), 120),
        release_date: clean_text(item.get("release_date"), 10).filter(|d| is_iso_date(d)),
        intelligence_index: index("intelligence_index"),
        engineering_index: index("engineering_index"),
        finance_index: index("finance_index"),
        legal_index: index("legal_index"),
        healthcare_index: index("healthcare_index"),
        strategy_index: index("strategy_index"),
        economics_index: index("economics_index"),
        index_cost_usd: pos_f64(item.get("index_cost_usd")),
        index_cost_per_task_usd: pos_f64(item.get("index_cost_per_task_usd")),
        tokens_per_second: pos_f64(item.get("tokens_per_second")),
        ttft_seconds: index("ttft_seconds"),
        ttfa_seconds: index("ttfa_seconds"),
        price,
    })
}

/// Remove prefixo de provedor (`anthropic/`), sufixo de contexto (`[1m]`), tag (`:thinking`) e a data
/// no fim (`-20251001` ou `-2024-08-06`). Também o que o Bedrock (`us.anthropic.claude-…-v1:0`) e o Vertex (`claude-…@20250805`)
/// põem em volta do nome.
pub(crate) fn strip_model_decorations(raw: &str) -> &str {
    let s = raw.trim();
    let s = s.rsplit_once('/').map_or(s, |(_, tail)| tail);
    let s = s.split('[').next().unwrap_or(s);
    let s = s.split([':', '@']).next().unwrap_or(s);
    let s = s.trim();
    let s = match s.rsplit_once("anthropic.") {
        Some((_, model)) => match model.rsplit_once("-v") {
            Some((name, version)) if !version.is_empty() && version.bytes().all(|b| b.is_ascii_digit()) => name,
            _ => model,
        },
        None => s,
    };
    if s.len() > 11 && s.is_char_boundary(s.len() - 11) {
        let (base, tail) = s.split_at(s.len() - 11);
        if tail.starts_with('-') && is_iso_date(&tail[1..]) {
            return base;
        }
    }
    match s.rsplit_once('-') {
        Some((base, date)) if date.len() == 8 && date.bytes().all(|b| b.is_ascii_digit()) => base,
        _ => s,
    }
}

/// Remove texto entre parênteses do nome de exibição (`"Claude Opus 5.5 (max)"` → `"Claude Opus 5.5"`).
fn strip_parens(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut depth = 0usize;
    for c in raw.chars() {
        match c {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            _ if depth == 0 => out.push(c),
            _ => {}
        }
    }
    out
}

/// Normaliza um ID ou nome em slug ASCII em minúsculas separado por hífens (`gpt-6.2-sol` → `gpt-6-2-sol`).
pub fn canonical_slug(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut prev_dash = true;
    for c in raw.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash {
            out.push('-');
            prev_dash = true;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    out
}

/// Só esforço e modo de raciocínio: `-max` e `-preview` ficam de fora porque nomeiam modelos distintos
/// (`gpt-5.1-codex-max` não é o `gpt-5.1-codex`).
const VARIANT_SUFFIXES: &[&str] = &[
    "-non-reasoning",
    "-reasoning",
    "-thinking",
    "-adaptive",
    "-xhigh",
    "-high",
    "-medium",
    "-low",
    "-minimal",
    "-latest",
    "-default",
];

fn strip_variant_suffix(slug: &str) -> &str {
    let mut current = slug;
    loop {
        let mut stripped = false;
        for suffix in VARIANT_SUFFIXES {
            if let Some(rest) = current.strip_suffix(suffix)
                && !rest.is_empty()
            {
                current = rest;
                stripped = true;
                break;
            }
        }
        if !stripped {
            return current;
        }
    }
}

const CLAUDE_FAMILIES: &[&str] = &["opus", "sonnet", "haiku", "fable", "mythos"];

/// Gera a variante invertida de slugs da Anthropic (`claude-opus-5-5` ↔ `claude-5-5-opus`), pois o
/// serviço usa as duas ordens entre gerações do Claude.
fn claude_swapped(slug: &str) -> Option<String> {
    let rest = slug.strip_prefix("claude-")?;
    for family in CLAUDE_FAMILIES {
        if let Some(ver) = rest.strip_prefix(family).and_then(|s| s.strip_prefix('-'))
            && !ver.is_empty()
            && ver.chars().next().is_some_and(|c| c.is_ascii_digit())
        {
            return Some(format!("claude-{ver}-{family}"));
        }
        if let Some(ver) = rest.strip_suffix(family).and_then(|s| s.strip_suffix('-'))
            && !ver.is_empty()
            && ver.chars().next().is_some_and(|c| c.is_ascii_digit())
        {
            return Some(format!("claude-{family}-{ver}"));
        }
    }
    None
}

fn candidate_keys(model_id: &str, model_name: Option<&str>) -> Vec<String> {
    let mut keys = Vec::new();
    let mut push = |key: String| {
        if !key.is_empty() && !keys.contains(&key) {
            keys.push(key);
        }
    };
    let mut push_with_claude = |slug: String| {
        push(slug.clone());
        if let Some(swapped) = claude_swapped(&slug) {
            push(swapped);
        }
        if CLAUDE_FAMILIES.iter().any(|family| slug.starts_with(&format!("{family}-"))) {
            let full = format!("claude-{slug}");
            if let Some(swapped) = claude_swapped(&full) {
                push(full);
                push(swapped);
            } else {
                push(full);
            }
        }
    };

    push_with_claude(canonical_slug(strip_model_decorations(model_id)));
    if let Some(name) = model_name {
        push_with_claude(canonical_slug(strip_model_decorations(&strip_parens(name))));
    }
    keys
}

/// Entre candidatos ao mesmo modelo, o de maior índice de inteligência (a variante de mais esforço).
fn prefer_benchmark(a: &ModelBenchmark, b: &ModelBenchmark) -> Ordering {
    b.intelligence_index
        .is_some()
        .cmp(&a.intelligence_index.is_some())
        .then_with(|| b.intelligence_index.partial_cmp(&a.intelligence_index).unwrap_or(Ordering::Equal))
        .then_with(|| a.slug.len().cmp(&b.slug.len()))
        .then_with(|| a.slug.cmp(&b.slug))
        .then_with(|| a.name.cmp(&b.name))
}

/// Os benchmarks em cache com as chaves de casamento já normalizadas: montar uma vez e consultar
/// várias (a indexação das sessões pergunta o preço a cada amostra).
#[derive(Debug, Clone, Default)]
pub struct BenchmarkIndex {
    models: Vec<ModelBenchmark>,
    /// Slug normalizado.
    exact: HashMap<String, usize>,
    /// Slug sem o sufixo de esforço ou raciocínio.
    base: HashMap<String, usize>,
    /// Nome de exibição sem parênteses.
    name: HashMap<String, usize>,
}

impl BenchmarkIndex {
    pub fn new(models: Vec<ModelBenchmark>) -> Self {
        let mut index = Self { models, ..Self::default() };
        for i in 0..index.models.len() {
            let slug = canonical_slug(&index.models[i].slug);
            let base = strip_variant_suffix(&slug).to_owned();
            let name = canonical_slug(&strip_parens(&index.models[i].name));
            for (map, key) in [(&mut index.exact, slug), (&mut index.base, base), (&mut index.name, name)] {
                if key.is_empty() {
                    continue;
                }
                let best = map.entry(key).or_insert(i);
                if prefer_benchmark(&index.models[i], &index.models[*best]) == Ordering::Less {
                    *best = i;
                }
            }
        }
        index
    }

    pub fn is_empty(&self) -> bool {
        self.models.is_empty()
    }

    /// Encontra o benchmark de um modelo da CLI (`id` e `name` opcionais). Exige igualdade completa dos
    /// tokens de versão (`claude-opus-4` nunca casa com `claude-opus-4-8`). Em ordem: slug exato, slug
    /// sem sufixo de esforço e nome de exibição sem parênteses; o id vale antes do nome.
    pub fn find(&self, model_id: &str, model_name: Option<&str>) -> Option<&ModelBenchmark> {
        if self.models.is_empty() {
            return None;
        }
        let keys = candidate_keys(model_id, model_name);
        let found = keys
            .iter()
            .find_map(|key| self.exact.get(key))
            .or_else(|| keys.iter().find_map(|key| self.base.get(strip_variant_suffix(key))))
            .or_else(|| keys.iter().find_map(|key| self.name.get(key)))?;
        self.models.get(*found)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn model(slug: &str, name: &str, intelligence: f64) -> ModelBenchmark {
        ModelBenchmark { slug: slug.into(), name: name.into(), intelligence_index: Some(intelligence), ..Default::default() }
    }

    fn sample_index() -> BenchmarkIndex {
        BenchmarkIndex::new(vec![
            model("claude-opus-5-5", "Claude Opus 5.5", 61.0),
            model("claude-opus-4-8", "Claude Opus 4.8", 55.0),
            model("claude-haiku-4-5", "Claude Haiku 4.5", 41.0),
            model("gpt-6-2-sol-high", "GPT-6.2-Sol (high)", 60.0),
            model("gpt-6-2-sol-low", "GPT-6.2-Sol (low)", 54.0),
            model("gpt-5-1-codex", "GPT-5.1 Codex", 50.0),
            // O esforço no nome com o mesmo slug: fica a linha de maior índice.
            model("glm-5-3", "GLM-5.3", 28.0),
            model("glm-5-3", "GLM-5.3 (Max)", 31.7),
        ])
    }

    fn slug_of<'a>(index: &'a BenchmarkIndex, id: &str, name: Option<&str>) -> Option<&'a str> {
        index.find(id, name).map(|m| m.slug.as_str())
    }

    #[test]
    fn o_que_o_provedor_devolve_e_conferido() {
        let models = read_models(&json!({ "models": [
            { "id": "a1", "slug": "claude-opus-5-5", "name": "Claude Opus 5.5 (max)", "creator": "Anthropic", "release_date": "2026-08-18",
              "intelligence_index": 59.1, "tokens_per_second": 0, "ttft_seconds": 0, "price": { "input": 4.0, "output": 20.0, "cached": 0.4, "cache_write": -1 } },
            { "slug": "gratis", "name": "Grátis\u{7}", "price": { "input": 0, "output": 0 } },
            { "slug": "gratis", "name": "Grátis", "release_date": "ontem", "intelligence_index": -3, "price": { "input": 0, "output": 0 } },
            { "slug": "", "name": "inválido" }, { "name": "sem slug" }, 3
        ] }));
        assert_eq!(models.iter().map(|m| m.slug.as_str()).collect::<Vec<_>>(), ["claude-opus-5-5", "gratis"]);
        assert_eq!(models[0].price, Some(ModelPrice { input: 4.0, output: 20.0, cached: Some(0.4), cache_write: None }));
        assert_eq!((models[0].tokens_per_second, models[0].ttft_seconds), (None, Some(0.0)));
        assert_eq!((models[1].release_date.as_ref(), models[1].intelligence_index, models[1].price.as_ref()), (None, None, None));
    }

    #[test]
    fn casa_ids_das_clis_com_slugs_do_servico() {
        let index = sample_index();

        // Provedor + contexto longo + data (nos dois formatos)
        assert_eq!(slug_of(&index, "anthropic/claude-opus-5-5[1m]", None), Some("claude-opus-5-5"));
        assert_eq!(slug_of(&index, "claude-haiku-4-5-20251001", None), Some("claude-haiku-4-5"));
        assert_eq!(slug_of(&index, "claude-haiku-4-5-2025-10-01", None), Some("claude-haiku-4-5"));

        // Bedrock e Vertex.
        assert_eq!(slug_of(&index, "us.anthropic.claude-haiku-4-5-20251001-v1:0", None), Some("claude-haiku-4-5"));
        assert_eq!(slug_of(&index, "bedrock/global.anthropic.claude-opus-5-5[1m]", None), Some("claude-opus-5-5"));
        assert_eq!(slug_of(&index, "claude-haiku-4-5@20251001", None), Some("claude-haiku-4-5"));

        // Alias do Claude Code (`opus` com displayName `Opus 5.5`)
        assert_eq!(slug_of(&index, "opus", Some("Opus 5.5")), Some("claude-opus-5-5"));

        // Ordem invertida usada em alguns slugs do Artificial Analysis (`claude-4-5-haiku` ↔ `claude-haiku-4-5`)
        assert_eq!(slug_of(&index, "claude-4-5-haiku", None), Some("claude-haiku-4-5"));
        let swapped = BenchmarkIndex::new(vec![model("claude-5-5-sonnet-thinking", "Claude 5.5 Sonnet", 58.0)]);
        assert_eq!(slug_of(&swapped, "claude-sonnet-5-5", None), Some("claude-5-5-sonnet-thinking"));

        // Codex com ponto na versão + variantes de esforço (`high` ganha pelo maior índice)
        assert_eq!(slug_of(&index, "openai-codex/gpt-6.2-sol", None), Some("gpt-6-2-sol-high"));

        // Linhas com o mesmo slug: vale a de maior índice.
        assert_eq!(index.find("glm-5.3", None).map(|m| m.name.as_str()), Some("GLM-5.3 (Max)"));

        // Versão diferente não pode dar falso positivo (`claude-opus-4` não casa com `claude-opus-4-8`)
        assert_eq!(slug_of(&index, "claude-opus-4", None), None);
        assert_eq!(slug_of(&index, "modelo-inexistente", None), None);
    }

    #[test]
    fn max_e_preview_sao_modelos_distintos() {
        let index = sample_index();
        assert_eq!(slug_of(&index, "gpt-5.1-codex", None), Some("gpt-5-1-codex"));
        assert_eq!(slug_of(&index, "gpt-5.1-codex-max", None), None);
        assert_eq!(slug_of(&index, "gpt-5.1-codex-preview", None), None);

        let so_max = BenchmarkIndex::new(vec![model("gpt-5-1-codex-max", "GPT-5.1 Codex Max", 55.0)]);
        assert_eq!(slug_of(&so_max, "gpt-5.1-codex", None), None);
        assert_eq!(slug_of(&so_max, "gpt-5.1-codex-max", None), Some("gpt-5-1-codex-max"));
    }
}
