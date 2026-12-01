//! A regra de custo, numa função pura usada pelas tarefas (no fim de cada turno, pelo `Runner`) e pelas
//! sessões locais (na consulta, por `Manager::session_cost`). Antes cada lado tinha a sua e elas
//! divergiram; agora as duas origens passam por [`usage_cost`].
//!
//! O que a função decide:
//! - O custo informado pela CLI vale quando existe. Sem ele, o custo é estimado pelos tokens com o
//!   preço do modelo (`estimated`).
//! - Num plano por assinatura não há gasto por token: o valor vira equivalente em API
//!   (`api_equivalent`), que não é gasto mas conta nos tetos. O custo que o Oh My Pi informa é sempre o
//!   preço de lista (ele calcula mesmo com login por assinatura), então também vira equivalente em API.
//!
//! Nas tarefas o custo fica **gravado** (`cost_usd`, `api_equivalent_usd`, `Task.usage_by_model`) pelo
//! `Runner::finish_turn`, porque os tetos e as estatísticas somam em SQL e o plano de cada turno não volta
//! depois; nas sessões locais ele é calculado na consulta. No Codex, `finish_turn` lê plano e modelo da
//! sessão (`sessions::codex_turn`) e estima com `ModelPrice::cost` pelos tokens do turno
//! (`TokenUsage.cached` separa o cache); o preço vem de `Manager::model_price`.

use crate::model::{AgentKind, ModelPrice, TokenUsage};

/// O uso a ser cobrado e o que se sabe da conta.
#[derive(Debug, Clone, Copy)]
pub struct UsageInput<'a> {
    pub agent: AgentKind,
    /// Modelo do uso; vazio quando a CLI não disse.
    pub model: &'a str,
    pub tokens: &'a TokenUsage,
    /// Custo que a própria CLI informou (Claude Code no `result`, Oh My Pi por mensagem).
    pub reported_usd: Option<f64>,
    /// A conta é um plano por assinatura: o Codex grava o plano na sessão; para o Claude Code, ter
    /// limites de plano registrados.
    pub subscription: bool,
    /// Preço do modelo, se conhecido. Só usado quando a CLI não informou custo.
    pub price: Option<ModelPrice>,
}

/// Resultado de [`usage_cost`].
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct UsageCost {
    /// Gasto em dólares.
    pub spent: Option<f64>,
    /// `spent` foi calculado pelos tokens, porque a CLI não informou.
    pub estimated: bool,
    /// Quanto custaria pela API, num plano por assinatura. Não é gasto.
    pub api_equivalent: Option<f64>,
}

impl UsageCost {
    /// Soma no total que conta nos tetos (gasto + equivalente em API).
    pub fn consumed(&self) -> f64 {
        self.spent.unwrap_or(0.0) + self.api_equivalent.unwrap_or(0.0)
    }
}

/// Custo de um uso. Sem custo informado e sem preço (ou sem modelo), devolve tudo vazio.
pub fn usage_cost(input: &UsageInput) -> UsageCost {
    let list_price = input.subscription || crate::adapters::of(input.agent).always_list_price();
    let (usd, estimated) = match input.reported_usd {
        Some(usd) => (usd, false),
        None => {
            let price = input.price.filter(|_| !input.model.trim().is_empty());
            let Some(price) = price else { return UsageCost::default() };
            (price.cost(input.tokens), true)
        }
    };
    if list_price {
        UsageCost { spent: None, estimated: false, api_equivalent: Some(usd) }
    } else {
        UsageCost { spent: Some(usd), estimated, api_equivalent: None }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PRICE: ModelPrice = ModelPrice { input: 1.0, output: 10.0, cached: Some(0.1), cache_write: None };
    const TOKENS: TokenUsage = TokenUsage { input: 1_000_000, output: 100_000, cached: 0, cache_write: 0 };

    fn input(agent: AgentKind) -> UsageInput<'static> {
        UsageInput { agent, model: "m", tokens: &TOKENS, reported_usd: None, subscription: false, price: Some(PRICE) }
    }

    #[test]
    fn sem_custo_informado_estima_pelo_preco() {
        assert_eq!(usage_cost(&input(AgentKind::Codex)), UsageCost { spent: Some(2.0), estimated: true, api_equivalent: None });
    }

    #[test]
    fn plano_por_assinatura_vira_equivalente_em_api() {
        let cost = usage_cost(&UsageInput { subscription: true, ..input(AgentKind::Codex) });
        assert_eq!(cost, UsageCost { spent: None, estimated: false, api_equivalent: Some(2.0) });
        assert_eq!(cost.consumed(), 2.0);
    }

    #[test]
    fn custo_informado_vale_mesmo_com_preco() {
        let api = usage_cost(&UsageInput { reported_usd: Some(0.5), ..input(AgentKind::ClaudeCode) });
        assert_eq!(api, UsageCost { spent: Some(0.5), estimated: false, api_equivalent: None });
        let plan = usage_cost(&UsageInput { reported_usd: Some(0.5), subscription: true, ..input(AgentKind::ClaudeCode) });
        assert_eq!(plan, UsageCost { spent: None, estimated: false, api_equivalent: Some(0.5) });
    }

    #[test]
    fn custo_do_oh_my_pi_e_sempre_preco_de_lista() {
        let cost = usage_cost(&UsageInput { reported_usd: Some(0.25), ..input(AgentKind::Omp) });
        assert_eq!(cost, UsageCost { spent: None, estimated: false, api_equivalent: Some(0.25) });
    }

    #[test]
    fn sem_preco_ou_sem_modelo_nao_ha_custo() {
        assert_eq!(usage_cost(&UsageInput { price: None, ..input(AgentKind::Codex) }), UsageCost::default());
        assert_eq!(usage_cost(&UsageInput { model: " ", ..input(AgentKind::Codex) }), UsageCost::default());
    }
}
