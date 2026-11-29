//! Benchmarks e preços de modelos vindos da API v2 do Artificial Analysis.
//!
//! Este módulo é puro (sem rede): define os tipos compartilhados com o daemon e o app, o parser da
//! resposta JSON da API v2 e o casamento determinístico entre os IDs das CLIs (`claude`, `codex`,
//! `omp`) e os slugs do Artificial Analysis. As chamadas HTTP e a chave ficam no daemon
//! (`crates/daemon/src/benchmarks.rs`).
//!
//! Licença: os dados pertencem ao Artificial Analysis e vêm da chave do próprio usuário (BYOK),
//! guardados só no cache local (`settings`, chave [`CACHE_KEY`]). Nunca embuta snapshot desses
//! dados no código ou no repositório.

use std::cmp::Ordering;
use std::collections::HashMap;

use anyhow::{Result, ensure};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::model::ModelPrice;

/// Chave na tabela `settings` que guarda o cache local de [`BenchmarkCache`].
pub const CACHE_KEY: &str = "model_benchmarks_cache";

/// Plano/endpoint consultado na API v2 do Artificial Analysis.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "core.ts")]
pub enum BenchmarkTier {
    /// `/api/v2/language/models/free` (plano gratuito, 100 req/dia).
    #[default]
    Free,
    /// `/api/v2/language/models` (planos Pro/Commercial).
    Pro,
}

impl BenchmarkTier {
    /// Caminho relativo à base `https://artificialanalysis.ai/api/v2`.
    pub const fn path(self) -> &'static str {
        match self {
            Self::Free => "/language/models/free",
            Self::Pro => "/language/models",
        }
    }
}

/// Métricas de qualidade, velocidade e preço de um modelo no Artificial Analysis.
///
/// Só entram os campos do plano gratuito (`FreeModelData` da especificação da API v2). Os índices de
/// código e agêntico não existem mais: a API os devolve sempre nulos.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct ModelBenchmark {
    /// Identificador estável do modelo no Artificial Analysis (slugs e nomes podem mudar).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// Slug do modelo no Artificial Analysis (ex.: `claude-opus-5-5`).
    pub slug: String,
    /// Nome de exibição do modelo no Artificial Analysis; o esforço vem aqui (`GLM-5.3 (Max)`).
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub creator: Option<String>,
    /// Data de lançamento (`AAAA-MM-DD`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub release_date: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub intelligence_index: Option<f64>,
    /// Índices por domínio do plano gratuito.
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
    /// Tokens de saída por segundo (`performance_v3`; `performance` só enquanto a API ainda o preenche).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tokens_per_second: Option<f64>,
    /// Latência até o primeiro token, em segundos.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ttft_seconds: Option<f64>,
    /// Latência até o primeiro token da resposta, contando o raciocínio, em segundos.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ttfa_seconds: Option<f64>,
    /// Preço por milhão de tokens em dólares, quando a API informa valores maiores que zero.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub price: Option<ModelPrice>,
}

/// Cota da API na última consulta (cabeçalhos `X-RateLimit-*`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct BenchmarkQuota {
    pub limit: u32,
    pub remaining: u32,
    /// Quando a janela de 24 h recomeça.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reset_at: Option<DateTime<Utc>>,
}

/// Snapshot local da última consulta bem-sucedida à API do Artificial Analysis.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct BenchmarkCache {
    pub fetched_at: DateTime<Utc>,
    pub tier: BenchmarkTier,
    pub models: Vec<ModelBenchmark>,
    /// A consulta parou no teto de páginas com mais resultados na API.
    #[serde(default)]
    pub truncated: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quota: Option<BenchmarkQuota>,
}

/// Uma página interpretada da resposta JSON da API v2.
#[derive(Debug, Clone, PartialEq)]
pub struct ParsedPage {
    pub models: Vec<ModelBenchmark>,
    pub has_more: bool,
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

/// Interpreta uma página de `/language/models/free` ou `/language/models`.
/// Trata o JSON como entrada externa não confiável: descarta itens sem slug/nome e números inválidos.
pub fn parse_api_page(payload: &Value) -> Result<ParsedPage> {
    let items = payload
        .get("data")
        .and_then(Value::as_array)
        .ok_or_else(|| anyhow::anyhow!("resposta inesperada da API: campo `data` ausente"))?;

    let mut models = Vec::with_capacity(items.len());
    for item in items {
        let Some(slug) = clean_text(item.get("slug"), 160) else { continue };
        let Some(name) = clean_text(item.get("name"), 200) else { continue };
        let creator = clean_text(item.pointer("/model_creator/name"), 120)
            .or_else(|| clean_text(item.pointer("/model_creator/slug"), 120));

        let evals = item.get("evaluations");
        let index = |key: &str| non_neg_f64(evals.and_then(|e| e.get(format!("artificial_analysis_{key}_index"))));

        // `performance` (medianas) vem todo nulo a partir de 10/12/2026: `performance_v3` é a fonte.
        let perf = item.get("performance");
        let perf_v3 = item.get("performance_v3");
        let tokens_per_second = pos_f64(perf_v3.and_then(|p| p.get("mean_output_tokens_per_second")))
            .or_else(|| pos_f64(perf.and_then(|p| p.get("median_output_tokens_per_second"))));
        let ttft_seconds = non_neg_f64(perf_v3.and_then(|p| p.get("mean_time_to_first_token_seconds")))
            .or_else(|| non_neg_f64(perf.and_then(|p| p.get("median_time_to_first_token_seconds"))));
        let ttfa_seconds = non_neg_f64(perf_v3.and_then(|p| p.get("mean_time_to_first_answer_token_seconds")))
            .or_else(|| non_neg_f64(perf.and_then(|p| p.get("median_time_to_first_answer_token_seconds"))));

        let pricing = item.get("pricing");
        let price = match (
            non_neg_f64(pricing.and_then(|p| p.get("price_1m_input_tokens"))),
            non_neg_f64(pricing.and_then(|p| p.get("price_1m_output_tokens"))),
        ) {
            (Some(input), Some(output)) if input > 0.0 || output > 0.0 => Some(ModelPrice {
                input,
                output,
                cached: non_neg_f64(pricing.and_then(|p| p.get("price_1m_cache_hit_tokens"))),
                cache_write: non_neg_f64(pricing.and_then(|p| p.get("price_1m_cache_write_tokens"))),
            }),
            _ => None,
        };

        let index_cost = item.get("artificial_analysis_intelligence_index_cost");
        models.push(ModelBenchmark {
            id: clean_text(item.get("id"), 80),
            slug,
            name,
            creator,
            release_date: clean_text(item.get("release_date"), 10).filter(|d| is_iso_date(d)),
            intelligence_index: index("intelligence"),
            engineering_index: index("engineering"),
            finance_index: index("finance_and_accounting"),
            legal_index: index("legal"),
            healthcare_index: index("healthcare_and_medical"),
            strategy_index: index("strategy_and_ops"),
            economics_index: index("economics"),
            index_cost_usd: pos_f64(index_cost.and_then(|c| c.get("total_cost"))),
            index_cost_per_task_usd: pos_f64(index_cost.and_then(|c| c.pointer("/cost_per_task/total_cost"))),
            tokens_per_second,
            ttft_seconds,
            ttfa_seconds,
            price,
        });
    }

    let pagination = payload.get("pagination");
    let has_more = pagination
        .and_then(|p| p.get("has_more"))
        .and_then(Value::as_bool)
        .unwrap_or_else(|| {
            match (
                pagination.and_then(|p| p.get("page")).and_then(Value::as_u64),
                pagination.and_then(|p| p.get("total_pages")).and_then(Value::as_u64),
            ) {
                (Some(page), Some(total)) => page < total,
                _ => false,
            }
        });

    ensure!(!items.is_empty() || !has_more, "página vazia sinalizando mais resultados");
    Ok(ParsedPage { models, has_more })
}

/// Remove prefixo de provedor (`anthropic/`), sufixo de contexto (`[1m]`), tag (`:thinking`) e a data
/// no fim (`-20251001` ou `-2024-08-06`).
fn strip_model_decorations(raw: &str) -> &str {
    let s = raw.trim();
    let s = s.rsplit_once('/').map_or(s, |(_, tail)| tail);
    let s = s.split('[').next().unwrap_or(s);
    let s = s.split(':').next().unwrap_or(s);
    let s = s.trim();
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
/// Artificial Analysis usa as duas ordens entre gerações do Claude.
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
    fn interpreta_pagina_da_api_v2_e_descarta_lixo() {
        // Formato do plano gratuito na especificação: índices de código e agêntico sempre nulos.
        let payload = json!({
            "tier": "free",
            "pagination": { "page": 1, "page_size": 200, "total_pages": 2, "has_more": true },
            "data": [
                {
                    "id": "cd684ea4-b475-4269-b001-d469d06d8a7a",
                    "slug": "claude-opus-5-5",
                    "name": "Claude Opus 5.5 (max)",
                    "release_date": "2026-08-18",
                    "model_creator": { "name": "Anthropic" },
                    "evaluations": {
                        "artificial_analysis_intelligence_index": 59.1,
                        "artificial_analysis_coding_index": null,
                        "artificial_analysis_agentic_index": null,
                        "artificial_analysis_engineering_index": 37.6,
                        "artificial_analysis_finance_and_accounting_index": 42.1,
                        "artificial_analysis_legal_index": 35.8,
                        "artificial_analysis_healthcare_and_medical_index": 39.3,
                        "artificial_analysis_strategy_and_ops_index": 47.4,
                        "artificial_analysis_economics_index": 39.4
                    },
                    "artificial_analysis_intelligence_index_cost": { "total_cost": 3495.62, "cost_per_task": { "total_cost": 5.0093 } },
                    "pricing": {
                        "price_1m_input_tokens": 4.0,
                        "price_1m_output_tokens": 20.0,
                        "price_1m_cache_hit_tokens": 0.4,
                        "price_1m_cache_write_tokens": null
                    },
                    "performance": {
                        "median_output_tokens_per_second": 115.4,
                        "median_time_to_first_token_seconds": 1.12,
                        "median_time_to_first_answer_token_seconds": 27.19
                    },
                    "performance_v3": {
                        "mean_output_tokens_per_second": 62.36,
                        "mean_time_to_first_token_seconds": 3.45,
                        "mean_time_to_first_answer_token_seconds": 79.11
                    }
                },
                {
                    "slug": "modelo-sem-preco",
                    "name": "Modelo Grátis",
                    "release_date": "ontem",
                    "pricing": { "price_1m_input_tokens": 0.0, "price_1m_output_tokens": 0.0 },
                    "performance": {
                        "median_output_tokens_per_second": 88.5,
                        "median_time_to_first_token_seconds": 0.5
                    },
                    "performance_v3": null
                },
                { "slug": "", "name": "inválido" },
                { "name": "sem slug" }
            ]
        });

        let parsed = parse_api_page(&payload).unwrap();
        assert!(parsed.has_more);
        assert_eq!(parsed.models.len(), 2);

        let opus = &parsed.models[0];
        assert_eq!(opus.id.as_deref(), Some("cd684ea4-b475-4269-b001-d469d06d8a7a"));
        assert_eq!(opus.slug, "claude-opus-5-5");
        assert_eq!(opus.creator.as_deref(), Some("Anthropic"));
        assert_eq!(opus.release_date.as_deref(), Some("2026-08-18"));
        assert_eq!(opus.intelligence_index, Some(59.1));
        assert_eq!(opus.engineering_index, Some(37.6));
        assert_eq!(opus.finance_index, Some(42.1));
        assert_eq!(opus.legal_index, Some(35.8));
        assert_eq!(opus.healthcare_index, Some(39.3));
        assert_eq!(opus.strategy_index, Some(47.4));
        assert_eq!(opus.economics_index, Some(39.4));
        assert_eq!(opus.index_cost_usd, Some(3495.62));
        assert_eq!(opus.index_cost_per_task_usd, Some(5.0093));
        // `performance_v3` vale antes das medianas antigas.
        assert_eq!(opus.tokens_per_second, Some(62.36));
        assert_eq!(opus.ttft_seconds, Some(3.45));
        assert_eq!(opus.ttfa_seconds, Some(79.11));
        assert_eq!(
            opus.price,
            Some(ModelPrice { input: 4.0, output: 20.0, cached: Some(0.4), cache_write: None })
        );

        let free = &parsed.models[1];
        assert_eq!(free.price, None);
        assert_eq!(free.release_date, None);
        assert_eq!(free.tokens_per_second, Some(88.5));
        assert_eq!(free.ttft_seconds, Some(0.5));
    }

    #[test]
    fn casa_ids_das_clis_com_slugs_do_artificial_analysis() {
        let index = sample_index();

        // Provedor + contexto longo + data (nos dois formatos)
        assert_eq!(slug_of(&index, "anthropic/claude-opus-5-5[1m]", None), Some("claude-opus-5-5"));
        assert_eq!(slug_of(&index, "claude-haiku-4-5-20251001", None), Some("claude-haiku-4-5"));
        assert_eq!(slug_of(&index, "claude-haiku-4-5-2025-10-01", None), Some("claude-haiku-4-5"));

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
