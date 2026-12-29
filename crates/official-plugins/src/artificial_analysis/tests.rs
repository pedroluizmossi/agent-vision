use super::*;
use crate::testing::ask;

fn page() -> Value {
    json!({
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
    })
}

#[test]
fn a_pagina_da_api_vira_o_formato_do_contrato() {
    let reply = read(&page(), 1).unwrap();
    assert_eq!(reply["next_cursor"], "2");
    let opus = &reply["models"][0];
    let expected = json!({
        "id": "cd684ea4-b475-4269-b001-d469d06d8a7a", "slug": "claude-opus-5-5", "name": "Claude Opus 5.5 (max)", "creator": "Anthropic",
        "release_date": "2026-08-18", "intelligence_index": 59.1, "engineering_index": 37.6, "finance_index": 42.1, "legal_index": 35.8,
        "healthcare_index": 39.3, "strategy_index": 47.4, "economics_index": 39.4, "index_cost_usd": 3495.62, "index_cost_per_task_usd": 5.0093,
        // `performance_v3` vale antes das medianas antigas.
        "tokens_per_second": 62.36, "ttft_seconds": 3.45, "ttfa_seconds": 79.11,
        "price": { "input": 4.0, "output": 20.0, "cached": 0.4, "cache_write": null },
    });
    assert_eq!(opus, &expected);
    assert_eq!((&reply["models"][1]["tokens_per_second"], &reply["models"][1]["ttft_seconds"]), (&json!(88.5), &json!(0.5)));
    assert!(read(&json!({ "erro": 1 }), 1).is_err());
    assert!(read(&json!({ "data": [], "pagination": { "has_more": true } }), 1).is_err());
}

#[test]
fn cada_pedido_e_uma_pagina_do_plano_escolhido_e_a_recusa_diz_o_motivo() {
    let go = |params: Value, status: u16| ask(&OFFICIAL, "models/list", params, |_, _, _| (status, page()));
    let (reply, sent) = go(json!({}), 200);
    assert_eq!((sent[0].1.as_str(), &reply["next_cursor"]), ("https://artificialanalysis.ai/api/v2/language/models/free?page=1", &json!("2")));
    let (_, sent) = go(json!({ "config": { "tier": "pro" }, "cursor": "2" }), 200);
    assert_eq!(sent[0].1, "https://artificialanalysis.ai/api/v2/language/models?page=2");
    for (config, status, why) in [("free", 401, "recusada"), ("pro", 403, "plano Pro"), ("free", 429, "limite diário"), ("free", 503, "HTTP 503")] {
        let (reply, _) = go(json!({ "config": { "tier": config } }), status);
        assert!(reply["error"]["message"].as_str().unwrap().contains(why), "{reply}");
    }
}
