//! Projeção do uso até o fim de um período (`GET /api/stats/usage/forecast`).
//!
//! # Regras
//!
//! - **Puro e sem rede.** Recebe as linhas diárias do histórico de uso (`Store::durable_usage`, ADR 0015) e
//!   devolve quantis; não lê banco nem guarda estado. O `Manager` só busca as linhas e o dia de hoje.
//! - **Hoje fica fora do ajuste.** O dia corrente está incompleto: a série vai até ontem, e na previsão
//!   hoje vale no mínimo o que já foi gasto (`max(realizado, previsto)`).
//! - **Ausência não é zero antes do começo.** A série começa no primeiro dia com uso dentro da janela;
//!   depois dele, dia sem linha conta como zero.
//! - **Método pelo tamanho do histórico.** Menos de [`MIN_HISTORY_DAYS`]: sem projeção. Abaixo de
//!   [`HW_MIN_HISTORY_DAYS`]: média do mesmo dia da semana nas últimas semanas. Daí em diante, o
//!   Holt-Winters aditivo amortecido sobre `ln(1 + valor)` substitui a média **só se errar ao menos
//!   [`HW_MARGIN`] menos** que ela; diferença menor é ruído, e fica o método simples.
//! - **Avaliação fora da amostra, no horizonte da projeção** ([`evaluate`]). A partir de cada dia de origem
//!   nos últimos [`BACKTEST_DAYS`] dias, os dois métodos usam só o passado (o Holt-Winters escolhe os
//!   parâmetros de novo em cada origem) e preveem os `min(horizonte, EVAL_HORIZON)` dias seguintes; o erro é
//!   o da **soma** desses dias, que é o que a tela mostra, dividido pelo número de dias. Medir o Holt-Winters
//!   um passo à frente, com parâmetros escolhidos nos mesmos dias, o favorecia contra a média, que na
//!   prática prevê uma semana à frente.
//! - **Quantis por simulação.** [`PATHS`] caminhos sorteiam resíduos e os realimentam no modelo; os quantis
//!   do total saem da soma de cada caminho (somar o p90 de cada dia exageraria). Os resíduos do Holt-Winters
//!   são os erros de um passo fora da amostra da avaliação (os do ajuste final, escolhido sobre os mesmos
//!   dias, estreitariam a faixa); os da média já são fora da amostra. A semente é fixa: a mesma série dá
//!   sempre a mesma resposta.

use std::collections::BTreeMap;

use chrono::{Datelike, Days, NaiveDate};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::model::{AgentKind, UsageRow};
use crate::store::HistorySource;

/// Dias completos mínimos para haver projeção.
pub const MIN_HISTORY_DAYS: usize = 7;
/// Dias de treino mínimos do Holt-Winters em cada origem da avaliação.
pub const HW_MIN_TRAIN_DAYS: usize = 21;
/// Horizonte máximo da avaliação, em dias.
pub const EVAL_HORIZON: usize = 7;
/// Janelas completas mínimas para a avaliação do Holt-Winters valer.
pub const MIN_EVAL_WINDOWS: usize = 7;
/// Dias completos mínimos para tentar o Holt-Winters: treino mais as janelas de avaliação.
pub const HW_MIN_HISTORY_DAYS: usize = HW_MIN_TRAIN_DAYS + MIN_EVAL_WINDOWS + EVAL_HORIZON - 1;
/// Quanto o Holt-Winters precisa errar a menos que a média (fração do erro dela) para ser usado.
pub const HW_MARGIN: f64 = 0.1;
/// Janela das origens da avaliação.
pub const BACKTEST_DAYS: usize = 28;
/// Janela de histórico padrão e máxima (dias antes de hoje).
pub const DEFAULT_HISTORY_DAYS: u32 = 90;
pub const MAX_HISTORY_DAYS: u32 = 366;
/// Caminhos simulados.
pub const PATHS: usize = 1000;
/// Dias passados que a resposta devolve no mínimo (para o gráfico), além dos do período.
const RECENT_DAYS: u64 = 14;
const SEASON: usize = 7;
const PHI: f64 = 0.9;
const SEED: u64 = 0x9E37_79B9_7F4A_7C15;

/// O que se projeta.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum ForecastMetric {
    /// Gasto (`cost_usd`): informado pela CLI ou estimado pelo preço.
    Spent,
    /// Gasto mais o equivalente em API das assinaturas, como o custo mostrado do app.
    #[default]
    Equivalent,
    /// Tokens de entrada e saída.
    Tokens,
}

/// Até quando se projeta.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum ForecastPeriod {
    /// Do dia 1 ao fim do mês corrente.
    #[default]
    Month,
    /// De hoje até 30 dias à frente (hoje incluído).
    Next30,
}

/// Como a projeção saiu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum ForecastMethod {
    HoltWinters,
    WeeklyMean,
    /// Menos de [`MIN_HISTORY_DAYS`] dias de histórico: sem projeção.
    Insufficient,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct Quantiles {
    pub p10: f64,
    pub p50: f64,
    pub p90: f64,
}

/// Um dia já medido (o de hoje, parcial).
#[derive(Debug, Clone, PartialEq, Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct DayValue {
    /// `AAAA-MM-DD` no fuso pedido.
    pub day: String,
    pub value: f64,
}

/// Um dia previsto: o valor do dia e o acumulado do período até ele.
#[derive(Debug, Clone, PartialEq, Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct DayForecast {
    pub day: String,
    pub value: Quantiles,
    pub cumulative: Quantiles,
}

#[derive(Debug, Clone, PartialEq, Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct UsageForecast {
    pub metric: ForecastMetric,
    pub method: ForecastMethod,
    /// Primeiro dia do período, `AAAA-MM-DD`.
    pub period_start: String,
    /// Dia seguinte ao último do período (fim exclusivo).
    pub period_end: String,
    pub today: String,
    /// Dias completos usados no ajuste.
    pub history_days: u32,
    /// Já medido no período, hoje incluído.
    pub realized: f64,
    /// Total do período (realizado + previsto); `None` sem projeção.
    pub total: Option<Quantiles>,
    /// Do começo do período (ou de [`RECENT_DAYS`] atrás, o que vier antes) até hoje.
    pub history: Vec<DayValue>,
    /// De hoje ao fim do período; vazio sem projeção.
    pub daily: Vec<DayForecast>,
    /// Erro absoluto médio de um passo (na unidade da métrica) do Holt-Winters e da média por dia da
    /// semana; `None` quando o método não pôde ser avaliado.
    pub model_mae: Option<f64>,
    pub baseline_mae: Option<f64>,
    /// Fração dos caminhos em que o total passa de `budget`; só com orçamento e projeção.
    pub over_budget: Option<f64>,
    /// Tokens sem preço na janela: o valor em dinheiro fica subestimado.
    pub unpriced_tokens: u64,
}

/// Filtros da projeção: os mesmos do histórico, mais métrica, período e orçamento.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct ForecastQuery {
    #[serde(default)]
    pub source: HistorySource,
    pub project: Option<Uuid>,
    pub agent: Option<AgentKind>,
    pub model: Option<String>,
    pub preset: Option<Uuid>,
    /// Minutos do fuso do cliente em relação ao UTC (UTC-3 = -180).
    #[serde(default)]
    pub tz_offset: i32,
    #[serde(default)]
    pub metric: ForecastMetric,
    #[serde(default)]
    pub period: ForecastPeriod,
    /// Dias de histórico antes de hoje (padrão [`DEFAULT_HISTORY_DAYS`]).
    pub history_days: Option<u32>,
    /// Orçamento do período, na unidade da métrica.
    pub budget: Option<f64>,
}

/// Período `[início, fim)` que contém `today`.
pub fn period_bounds(period: ForecastPeriod, today: NaiveDate) -> (NaiveDate, NaiveDate) {
    match period {
        ForecastPeriod::Month => {
            let start = today.with_day(1).expect("dia 1 existe");
            (start, start.checked_add_months(chrono::Months::new(1)).expect("mês seguinte existe"))
        }
        ForecastPeriod::Next30 => (today, today + Days::new(30)),
    }
}

/// Primeiro dia que as linhas precisam cobrir.
pub fn first_needed_day(query: &ForecastQuery, today: NaiveDate) -> NaiveDate {
    let history = u64::from(query.history_days.unwrap_or(DEFAULT_HISTORY_DAYS).clamp(1, MAX_HISTORY_DAYS));
    let (start, _) = period_bounds(query.period, today);
    (today - Days::new(history)).min(start).min(today - Days::new(RECENT_DAYS - 1))
}

fn metric_value(row: &UsageRow, metric: ForecastMetric) -> f64 {
    let value = match metric {
        ForecastMetric::Spent => row.cost_usd,
        ForecastMetric::Equivalent => row.cost_usd + row.api_equivalent_usd,
        ForecastMetric::Tokens => (row.tokens_in + row.tokens_out) as f64,
    };
    if value.is_finite() { value.max(0.0) } else { 0.0 }
}

/// Monta a projeção a partir das linhas diárias (no fuso de `query.tz_offset`) e do dia de hoje.
pub fn build(rows: &[UsageRow], query: &ForecastQuery, today: NaiveDate) -> UsageForecast {
    let history_days = u64::from(query.history_days.unwrap_or(DEFAULT_HISTORY_DAYS).clamp(1, MAX_HISTORY_DAYS));
    let window_start = today - Days::new(history_days);
    let (period_start, period_end) = period_bounds(query.period, today);
    let mut by_day: BTreeMap<NaiveDate, f64> = BTreeMap::new();
    let mut unpriced_by_day: BTreeMap<NaiveDate, u64> = BTreeMap::new();
    for row in rows {
        let Ok(day) = NaiveDate::parse_from_str(&row.day, "%Y-%m-%d") else { continue };
        *by_day.entry(day).or_default() += metric_value(row, query.metric);
        *unpriced_by_day.entry(day).or_default() += row.unpriced_tokens;
    }
    let value = |day: NaiveDate| by_day.get(&day).copied().unwrap_or(0.0);
    // Série de ajuste: do primeiro dia com uso registrado na janela até ontem. Um dia com uso e
    // valor zero (assinatura vista pelo gasto real) é dado, não falta de histórico.
    let first_use = by_day.range(window_start..today).next().map(|(day, _)| *day);
    let series: Vec<f64> = first_use
        .map(|first| first.iter_days().take_while(|d| *d < today).map(value).collect())
        .unwrap_or_default();
    // Tokens sem preço só contam no que a projeção usa: a série ajustada e o período.
    let unpriced_from = first_use.map_or(period_start, |first| first.min(period_start));
    let unpriced_tokens = unpriced_by_day.range(unpriced_from..=today).map(|(_, n)| *n).fold(0u64, u64::saturating_add);
    let today_value = value(today);
    let realized_before: f64 = period_start.iter_days().take_while(|d| *d < today).map(value).sum();
    let history_from = period_start.min(today - Days::new(RECENT_DAYS - 1));
    let history = history_from.iter_days().take_while(|d| *d <= today)
        .map(|day| DayValue { day: day.to_string(), value: value(day) }).collect();
    let horizon = today.iter_days().take_while(|d| *d < period_end).count();
    let budget_left = query.budget.filter(|b| b.is_finite() && *b >= 0.0).map(|b| b - realized_before);
    let projection = project(&series, today_value, horizon, budget_left);
    let daily = projection.as_ref().map(|p| {
        today.iter_days().zip(p.daily.iter().zip(&p.cumulative)).map(|(day, (v, c))| DayForecast {
            day: day.to_string(), value: *v, cumulative: shift(*c, realized_before),
        }).collect()
    }).unwrap_or_default();
    UsageForecast {
        metric: query.metric,
        method: projection.as_ref().map_or(ForecastMethod::Insufficient, |p| p.method),
        period_start: period_start.to_string(),
        period_end: period_end.to_string(),
        today: today.to_string(),
        history_days: series.len() as u32,
        realized: realized_before + today_value,
        total: projection.as_ref().and_then(|p| p.cumulative.last()).map(|c| shift(*c, realized_before)),
        history,
        daily,
        model_mae: projection.as_ref().and_then(|p| p.model_mae),
        baseline_mae: projection.as_ref().and_then(|p| p.baseline_mae),
        over_budget: projection.as_ref().and_then(|p| p.over_budget),
        unpriced_tokens,
    }
}

fn shift(q: Quantiles, by: f64) -> Quantiles {
    Quantiles { p10: q.p10 + by, p50: q.p50 + by, p90: q.p90 + by }
}

/// Resultado da simulação, sem datas.
#[derive(Debug, Clone, PartialEq)]
pub struct Projection {
    pub method: ForecastMethod,
    /// Por dia do horizonte (o primeiro é hoje).
    pub daily: Vec<Quantiles>,
    /// Acumulado do horizonte até cada dia (sem o realizado antes de hoje).
    pub cumulative: Vec<Quantiles>,
    pub model_mae: Option<f64>,
    pub baseline_mae: Option<f64>,
    /// Fração dos caminhos cujo total do horizonte passa de `budget_left`.
    pub over_budget: Option<f64>,
}

/// Projeta `horizon` dias a partir de hoje. `history` são os dias completos até ontem; `today`, o já
/// medido hoje. `None` com menos de [`MIN_HISTORY_DAYS`] dias ou sem horizonte.
pub fn project(history: &[f64], today: f64, horizon: usize, budget_left: Option<f64>) -> Option<Projection> {
    if history.len() < MIN_HISTORY_DAYS || horizon == 0 {
        return None;
    }
    let history: Vec<f64> = history.iter().map(|v| if v.is_finite() { v.max(0.0) } else { 0.0 }).collect();
    let n = history.len();
    let Evaluation { model_mae, baseline_mae, model_residuals } = evaluate(&history, horizon);
    let use_hw = matches!((model_mae, baseline_mae), (Some(m), Some(b)) if m < b * (1.0 - HW_MARGIN));
    let mut rng = XorShift(SEED);
    let paths: Vec<Vec<f64>> = if use_hw {
        let hw = HoltWinters::best(&history);
        (0..PATHS).map(|_| hw.simulate(n, horizon, &model_residuals, &mut rng)).collect()
    } else {
        let residuals: Vec<f64> = (SEASON..n).map(|t| history[t] - seasonal_mean(&history, t)).collect();
        (0..PATHS).map(|_| {
            let mut values = history.clone();
            for _ in 0..horizon {
                let t = values.len();
                let noise = residuals.get(rng.below(residuals.len())).copied().unwrap_or(0.0);
                values.push((seasonal_mean(&values, t) + noise).max(0.0));
            }
            values.split_off(n)
        }).collect()
    };
    let paths: Vec<Vec<f64>> = paths.into_iter().map(|mut p| { p[0] = p[0].max(today); p }).collect();
    let mut daily = Vec::with_capacity(horizon);
    let mut cumulative = Vec::with_capacity(horizon);
    let mut sums = vec![0.0; PATHS];
    for h in 0..horizon {
        daily.push(quantiles(paths.iter().map(|p| p[h]).collect()));
        for (sum, path) in sums.iter_mut().zip(&paths) { *sum += path[h]; }
        cumulative.push(quantiles(sums.clone()));
    }
    let over_budget = budget_left.map(|left| sums.iter().filter(|s| **s > left).count() as f64 / PATHS as f64);
    Some(Projection {
        method: if use_hw { ForecastMethod::HoltWinters } else { ForecastMethod::WeeklyMean },
        daily, cumulative, model_mae, baseline_mae, over_budget,
    })
}

fn quantiles(mut values: Vec<f64>) -> Quantiles {
    values.sort_by(f64::total_cmp);
    let at = |q: f64| values[((q * values.len() as f64) as usize).min(values.len() - 1)];
    Quantiles { p10: at(0.1), p50: at(0.5), p90: at(0.9) }
}

/// Média do mesmo dia da semana nas três semanas anteriores; sem nenhuma, a dos últimos 7 dias.
fn seasonal_mean(values: &[f64], t: usize) -> f64 {
    let same: Vec<f64> = [7, 14, 21].iter().filter_map(|k| t.checked_sub(*k).and_then(|i| values.get(i))).copied().collect();
    if !same.is_empty() {
        return same.iter().sum::<f64>() / same.len() as f64;
    }
    let recent = &values[t.saturating_sub(SEASON)..t.min(values.len())];
    if recent.is_empty() { 0.0 } else { recent.iter().sum::<f64>() / recent.len() as f64 }
}

/// Previsão pontual dos `h` dias depois de `values` pela média por dia da semana, realimentando as
/// próprias previsões quando o dado ainda não existiria.
fn weekly_forecast(values: &[f64], h: usize) -> Vec<f64> {
    let mut extended = values.to_vec();
    for _ in 0..h {
        let t = extended.len();
        extended.push(seasonal_mean(&extended, t));
    }
    extended.split_off(values.len())
}

/// Resultado de [`evaluate`]: erro médio por dia da soma das janelas e os resíduos de um passo do
/// Holt-Winters fora da amostra (em `ln(1 + valor)`), para a simulação.
#[derive(Debug, Default)]
struct Evaluation {
    model_mae: Option<f64>,
    baseline_mae: Option<f64>,
    model_residuals: Vec<f64>,
}

/// Avaliação por origem móvel: em cada origem `o` dos últimos [`BACKTEST_DAYS`] dias, cada método vê só
/// `values[..o]` e prevê os `h` dias seguintes; o erro é `|soma prevista − soma real| / h`. Com o
/// Holt-Winters avaliável, os dois métodos são medidos nas mesmas janelas; sem ele, a média é medida em
/// todas as origens com uma semana antes.
fn evaluate(values: &[f64], horizon: usize) -> Evaluation {
    let n = values.len();
    let h = horizon.clamp(1, EVAL_HORIZON);
    let error = |predicted: &[f64], o: usize| (predicted.iter().sum::<f64>() - values[o..o + h].iter().sum::<f64>()).abs() / h as f64;
    let mean = |errors: &[f64]| (!errors.is_empty()).then(|| errors.iter().sum::<f64>() / errors.len() as f64);
    let first = n.saturating_sub(BACKTEST_DAYS);
    let last = n.checked_sub(h);
    let baseline_at = |o: usize| error(&weekly_forecast(&values[..o], h), o);
    let baseline_only = || Evaluation {
        baseline_mae: last.and_then(|last| mean(&(first.max(SEASON)..=last).map(baseline_at).collect::<Vec<_>>())),
        ..Default::default()
    };
    if n < HW_MIN_HISTORY_DAYS {
        return baseline_only();
    }
    let (mut model, mut baseline, mut residuals) = (Vec::new(), Vec::new(), Vec::new());
    for o in first.max(HW_MIN_TRAIN_DAYS)..n {
        let fit = HoltWinters::best(&values[..o]);
        let predicted = fit.forecast_log(o, h.min(n - o));
        residuals.push(values[o].ln_1p() - predicted[0]);
        if o + h <= n {
            let predicted: Vec<f64> = predicted.iter().map(|v| v.exp_m1().max(0.0)).collect();
            model.push(error(&predicted, o));
            baseline.push(baseline_at(o));
        }
    }
    if model.len() < MIN_EVAL_WINDOWS {
        return baseline_only();
    }
    Evaluation { model_mae: mean(&model), baseline_mae: mean(&baseline), model_residuals: residuals }
}

#[derive(Debug, Clone, Copy)]
struct Params { alpha: f64, beta: f64, gamma: f64 }

#[derive(Debug, Clone)]
struct State { level: f64, trend: f64, season: [f64; SEASON] }

impl State {
    /// Nível = média da 1ª semana; tendência = diferença para a média da 2ª, por dia.
    fn init(y: &[f64]) -> Self {
        let mean = |s: &[f64]| s.iter().sum::<f64>() / s.len() as f64;
        let (a, b) = (mean(&y[..SEASON]), mean(&y[SEASON..2 * SEASON]));
        let mut season = [0.0; SEASON];
        for (s, v) in season.iter_mut().zip(y) { *s = v - a; }
        Self { level: a, trend: (b - a) / SEASON as f64, season }
    }

    fn predict(&self, t: usize) -> f64 {
        self.level + PHI * self.trend + self.season[t % SEASON]
    }

    fn update(&mut self, t: usize, v: f64, p: Params) {
        let s = self.season[t % SEASON];
        let prev = self.level;
        self.level = p.alpha * (v - s) + (1.0 - p.alpha) * (prev + PHI * self.trend);
        self.trend = p.beta * (self.level - prev) + (1.0 - p.beta) * PHI * self.trend;
        self.season[t % SEASON] = p.gamma * (v - self.level) + (1.0 - p.gamma) * s;
    }
}

/// Holt-Winters aditivo amortecido em `ln(1 + y)`, com os parâmetros escolhidos numa grade pequena.
struct HoltWinters { params: Params, state: State, residuals: Vec<f64> }

impl HoltWinters {
    fn fit(y: &[f64], params: Params) -> Self {
        let mut state = State::init(y);
        let mut residuals = Vec::with_capacity(y.len());
        for (t, &v) in y.iter().enumerate().skip(SEASON) {
            residuals.push(v - state.predict(t));
            state.update(t, v, params);
        }
        Self { params, state, residuals }
    }

    fn best(raw: &[f64]) -> Self {
        let y: Vec<f64> = raw.iter().map(|v| v.ln_1p()).collect();
        let mut best: Option<(f64, Self)> = None;
        for alpha in [0.1, 0.2, 0.3, 0.5] {
            for beta in [0.0, 0.05, 0.1] {
                for gamma in [0.05, 0.1, 0.3] {
                    let fit = Self::fit(&y, Params { alpha, beta, gamma });
                    let mae = fit.residuals.iter().map(|r| r.abs()).sum::<f64>() / fit.residuals.len().max(1) as f64;
                    if best.as_ref().is_none_or(|(b, _)| mae < *b) { best = Some((mae, fit)); }
                }
            }
        }
        best.expect("grade não vazia").1
    }

    /// Previsão pontual dos `h` dias depois do ajuste, em `ln(1 + valor)`: realimentar a própria previsão
    /// mantém nível, tendência amortecida e sazonalidade, como a fórmula de `h` passos.
    fn forecast_log(&self, n: usize, h: usize) -> Vec<f64> {
        let mut state = self.state.clone();
        (0..h).map(|k| {
            let predicted = state.predict(n + k);
            state.update(n + k, predicted, self.params);
            predicted
        }).collect()
    }

    /// Um caminho: previsão + resíduo sorteado de `residuals`, realimentado no modelo; volta fora do log, ≥ 0.
    fn simulate(&self, n: usize, horizon: usize, residuals: &[f64], rng: &mut XorShift) -> Vec<f64> {
        let mut state = self.state.clone();
        (0..horizon).map(|h| {
            let t = n + h;
            let noise = residuals.get(rng.below(residuals.len())).copied().unwrap_or(0.0);
            let v = state.predict(t) + noise;
            state.update(t, v, self.params);
            v.exp_m1().max(0.0)
        }).collect()
    }
}

/// xorshift64*: suficiente para sortear resíduos, sem dependência e determinístico.
struct XorShift(u64);

impl XorShift {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        if n == 0 { 0 } else { (self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 33) as usize % n }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn weekly(weeks: usize, weekday: f64) -> Vec<f64> {
        (0..weeks * 7).map(|t| if t % 7 < 5 { weekday } else { 0.0 }).collect()
    }

    fn row(day: &str, cost: f64, api: f64) -> UsageRow {
        UsageRow {
            day: day.into(), agent: Some(AgentKind::ClaudeCode), model: None, cwd: String::new(), tasks: 1, failed: 0, cancelled: 0,
            cost_usd: cost, duration_s: 0.0, tokens_in: 10, tokens_out: 5, api_equivalent_usd: api, estimated_usd: 0.0,
            source: Default::default(), unpriced_tokens: 0, provider: None, project: None,
        }
    }

    #[test]
    fn sem_projecao_com_menos_de_sete_dias() {
        assert!(project(&[1.0; 6], 0.0, 10, None).is_none());
        assert!(project(&[1.0; 7], 0.0, 0, None).is_none());
    }

    #[test]
    fn serie_constante_projeta_o_mesmo_valor() {
        let p = project(&[5.0; 60], 0.0, 10, None).unwrap();
        let total = p.cumulative.last().unwrap();
        assert!((total.p50 - 50.0).abs() < 1.0, "{total:?}");
        assert!((total.p10 - total.p90).abs() < 1.0);
    }

    #[test]
    fn serie_zerada_projeta_zero() {
        let p = project(&[0.0; 30], 0.0, 5, Some(1.0)).unwrap();
        assert_eq!(p.cumulative.last().unwrap().p90, 0.0);
        assert_eq!(p.over_budget, Some(0.0));
    }

    #[test]
    fn ciclo_semanal_e_recuperado() {
        // Começa numa segunda (t % 7 == 0): os dias 5 e 6 de cada semana são o fim de semana.
        let p = project(&weekly(8, 10.0), 0.0, 7, None).unwrap();
        for (h, q) in p.daily.iter().enumerate() {
            let esperado = if h < 5 { 10.0 } else { 0.0 };
            assert!((q.p50 - esperado).abs() < 1.5, "dia {h}: {q:?}");
        }
    }

    #[test]
    fn pouco_historico_usa_a_media_por_dia_da_semana() {
        let p = project(&weekly(2, 10.0), 0.0, 7, None).unwrap();
        assert_eq!(p.method, ForecastMethod::WeeklyMean);
        assert!(p.model_mae.is_none());
    }

    /// Ruído determinístico em [0, 1).
    fn ruido(t: usize) -> f64 {
        ((t as f64 * 12.9898).sin() * 43_758.545_3).fract().abs()
    }

    #[test]
    fn ciclo_semanal_puro_fica_com_a_media() {
        let p = project(&weekly(10, 10.0), 0.0, 30, None).unwrap();
        assert_eq!(p.method, ForecastMethod::WeeklyMean);
        assert_eq!(p.baseline_mae, Some(0.0));
        assert!(p.model_mae.is_some(), "com 70 dias o Holt-Winters é avaliado");
    }

    #[test]
    fn tendencia_sustentada_fica_com_o_holt_winters() {
        let serie: Vec<f64> = (0..70).map(|t| (5.0 + 0.5 * t as f64) * if t % 7 < 5 { 1.0 } else { 0.3 }).collect();
        let p = project(&serie, 0.0, 30, None).unwrap();
        assert_eq!(p.method, ForecastMethod::HoltWinters, "{:?} {:?}", p.model_mae, p.baseline_mae);
        assert!(p.model_mae.unwrap() < p.baseline_mae.unwrap() * (1.0 - HW_MARGIN));
    }

    #[test]
    fn semana_de_pico_que_volta_ao_normal_fica_com_a_media() {
        // Uma semana com 4× o uso e depois volta ao normal. Ajustado nesses mesmos dias e medido um passo à
        // frente, o Holt-Winters errava menos que a média (5,05 contra 8,96 por dia) e era escolhido; fora da
        // amostra e na soma da semana, ele carrega o pico para frente e erra mais.
        let serie: Vec<f64> = (0..70)
            .map(|t| (if (50..57).contains(&t) { 40.0 } else { 10.0 }) * if t % 7 < 5 { 1.0 } else { 0.3 } * (0.8 + 0.4 * ruido(t)))
            .collect();
        let p = project(&serie, 0.0, 30, None).unwrap();
        assert_eq!(p.method, ForecastMethod::WeeklyMean, "{:?} {:?}", p.model_mae, p.baseline_mae);
        assert!(p.model_mae.unwrap() > p.baseline_mae.unwrap());
    }

    #[test]
    fn holt_winters_precisa_de_treino_e_janelas_de_avaliacao() {
        let curta: Vec<f64> = (0..HW_MIN_HISTORY_DAYS - 1).map(|t| 5.0 + t as f64).collect();
        let p = project(&curta, 0.0, 30, None).unwrap();
        assert_eq!(p.method, ForecastMethod::WeeklyMean);
        assert!(p.model_mae.is_none() && p.baseline_mae.is_some());
        let longa: Vec<f64> = (0..HW_MIN_HISTORY_DAYS).map(|t| 5.0 + t as f64).collect();
        assert!(project(&longa, 0.0, 30, None).unwrap().model_mae.is_some());
    }

    #[test]
    fn avaliacao_mede_o_holt_winters_no_horizonte_da_projecao() {
        // Passeio aleatório: um passo à frente o Holt-Winters acerta perto do último valor; na soma de uma
        // semana o erro por dia cresce. A média semanal já prevê a partir de uma semana atrás, então o erro
        // dela não muda até 7 dias: medir o Holt-Winters em um passo o comparava num cenário mais fácil.
        let mut nivel = 20.0;
        let serie: Vec<f64> = (0..60).map(|t| { nivel = (nivel + 6.0 * (ruido(t) - 0.5)).max(1.0); nivel }).collect();
        let um = evaluate(&serie, 1);
        let semana = evaluate(&serie, 7);
        assert!(semana.model_mae.unwrap() > um.model_mae.unwrap(), "{um:?} {semana:?}");
        assert_eq!(semana.model_residuals.len(), um.model_residuals.len(), "os resíduos são sempre de um passo");
    }

    #[test]
    fn hoje_nunca_fica_abaixo_do_ja_medido() {
        let p = project(&weekly(4, 10.0), 40.0, 3, None).unwrap();
        assert!(p.daily[0].p10 >= 40.0);
    }

    #[test]
    fn mesma_serie_mesma_resposta() {
        let serie: Vec<f64> = (0..50).map(|t| (t as f64 * 1.7).sin().abs() * 8.0 + (t % 7) as f64).collect();
        assert_eq!(project(&serie, 2.0, 20, Some(100.0)), project(&serie, 2.0, 20, Some(100.0)));
    }

    #[test]
    fn total_simulado_fica_entre_soma_de_p10_e_de_p90() {
        let serie: Vec<f64> = (0..60).map(|t| ((t * 37 % 11) as f64) + if t % 7 < 5 { 6.0 } else { 0.5 }).collect();
        let p = project(&serie, 0.0, 30, None).unwrap();
        let total = p.cumulative.last().unwrap();
        let p10: f64 = p.daily.iter().map(|q| q.p10).sum();
        let p90: f64 = p.daily.iter().map(|q| q.p90).sum();
        assert!(total.p10 >= p10 && total.p90 <= p90, "{total:?} {p10} {p90}");
    }

    #[test]
    fn orcamento_conta_os_caminhos_acima() {
        let p = project(&[5.0; 30], 0.0, 10, Some(1000.0)).unwrap();
        assert_eq!(p.over_budget, Some(0.0));
        let p = project(&[5.0; 30], 0.0, 10, Some(1.0)).unwrap();
        assert_eq!(p.over_budget, Some(1.0));
    }

    #[test]
    fn periodo_do_mes_e_dos_proximos_trinta_dias() {
        let hoje = NaiveDate::from_ymd_opt(2026, 2, 10).unwrap();
        assert_eq!(period_bounds(ForecastPeriod::Month, hoje),
            (NaiveDate::from_ymd_opt(2026, 2, 1).unwrap(), NaiveDate::from_ymd_opt(2026, 3, 1).unwrap()));
        assert_eq!(period_bounds(ForecastPeriod::Next30, hoje).1, NaiveDate::from_ymd_opt(2026, 3, 12).unwrap());
    }

    #[test]
    fn build_soma_o_realizado_e_comeca_no_primeiro_dia_com_uso() {
        let hoje = NaiveDate::from_ymd_opt(2026, 11, 29).unwrap();
        let mut rows = Vec::new();
        for day in NaiveDate::from_ymd_opt(2026, 11, 1).unwrap().iter_days().take_while(|d| *d < hoje) {
            // Dois agents no mesmo dia somam; o fim de semana fica sem linha (zero).
            if day.weekday().num_days_from_monday() < 5 {
                rows.push(row(&day.to_string(), 1.0, 2.0));
                rows.push(row(&day.to_string(), 0.5, 0.0));
            }
        }
        rows.push(row("2026-11-29", 0.25, 0.0));
        let query = ForecastQuery { metric: ForecastMetric::Equivalent, period: ForecastPeriod::Month, budget: Some(200.0), ..Default::default() };
        let f = build(&rows, &query, hoje);
        assert_eq!(f.period_start, "2026-11-01");
        assert_eq!(f.period_end, "2026-12-01");
        // 01/11 é domingo: a série começa na segunda, 02/11, e vai até 28/11.
        assert_eq!(f.history_days, 27);
        assert_eq!(f.realized, 20.0 * 3.5 + 0.25);
        assert_eq!(f.daily.len(), 2);
        assert_eq!(f.daily[0].day, "2026-11-29");
        let total = f.total.unwrap();
        assert!(total.p50 >= f.realized && total.p50 < f.realized + 10.0, "{total:?}");
        assert_eq!(f.history.first().unwrap().day, "2026-11-01");
        assert_eq!(f.history.last().unwrap().value, 0.25);
        assert_eq!(f.over_budget, Some(0.0));
        let tokens = build(&rows, &ForecastQuery { metric: ForecastMetric::Tokens, ..query }, hoje);
        assert_eq!(tokens.realized, 40.0 * 15.0 + 15.0);
    }

    #[test]
    fn build_projeta_zero_para_quem_so_assina_e_ignora_tokens_sem_preco_antigos() {
        let hoje = NaiveDate::from_ymd_opt(2026, 11, 29).unwrap();
        let mut rows: Vec<UsageRow> = NaiveDate::from_ymd_opt(2026, 10, 1).unwrap().iter_days()
            .take_while(|d| *d < hoje).map(|day| row(&day.to_string(), 0.0, 3.0)).collect();
        rows.push(UsageRow { unpriced_tokens: 500, ..row("2026-09-01", 0.0, 0.0) });
        let query = ForecastQuery { metric: ForecastMetric::Spent, history_days: Some(30), ..Default::default() };
        let f = build(&rows, &query, hoje);
        assert_ne!(f.method, ForecastMethod::Insufficient, "dias com uso e gasto zero são histórico");
        assert_eq!(f.total.unwrap().p90, 0.0);
        assert_eq!(f.unpriced_tokens, 0, "o modelo sem preço ficou fora da série e do período");
    }

    #[test]
    fn build_sem_historico_suficiente() {
        let hoje = NaiveDate::from_ymd_opt(2026, 11, 29).unwrap();
        let f = build(&[row("2026-11-27", 1.0, 0.0)], &ForecastQuery::default(), hoje);
        assert_eq!(f.method, ForecastMethod::Insufficient);
        assert!(f.total.is_none() && f.daily.is_empty());
        assert_eq!(f.realized, 1.0);
    }
}
