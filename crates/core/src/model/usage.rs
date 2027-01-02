//! Tokens, custo, limites de uso e as linhas dos relatórios.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::AgentKind;

/// Até onde o acumulado da sessão já foi contado. `None` numa medida: não se sabe (a sessão andou por fora).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct SessionMeter {
    pub session: String,
    pub cost_usd: Option<f64>,
    pub tokens: Option<TokenUsage>,
}

/// O valor do turno a partir do total da sessão; `None` sem saber o que já foi contado. Um total menor que o
/// anterior quer dizer que a CLI recomeçou a conta.
fn since(base: Option<f64>, total: f64) -> Option<f64> {
    base.map(|base| if total < base { total } else { total - base })
}

impl SessionMeter {
    /// Troca um custo acumulado pelo do turno e anda a marca.
    pub fn cost_of_turn(&mut self, total: f64) -> Option<f64> {
        since(self.cost_usd.replace(total), total)
    }

    /// Como [`Self::cost_of_turn`], para os tokens.
    pub fn tokens_of_turn(&mut self, total: TokenUsage) -> Option<TokenUsage> {
        let base = self.tokens.replace(total)?;
        Some(total.checked_sub(base).unwrap_or(total))
    }
}

/// Uso agregado por dia, agent, modelo e pasta (`GET /api/stats/usage`). Só tarefas do usuário
/// e subtarefas contam igual: cada linha soma as tarefas criadas naquele dia local.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct UsageRow {
    /// Dia no fuso pedido, `AAAA-MM-DD`.
    pub day: String,
    pub agent: Option<AgentKind>,
    pub model: Option<String>,
    pub cwd: String,
    pub tasks: u64,
    pub failed: u64,
    /// Tarefas canceladas (já contadas em `tasks`, nunca em `failed`). Sessões locais ficam em 0.
    #[serde(default)]
    pub cancelled: u64,
    pub cost_usd: f64,
    /// Soma do tempo de execução das tarefas que já terminaram.
    pub duration_s: f64,
    /// Tokens somados (só das tarefas cujas CLIs informam).
    #[serde(default)]
    pub tokens_in: u64,
    #[serde(default)]
    pub tokens_out: u64,
    /// Quanto as tarefas feitas em planos por assinatura custariam pela API (estimado).
    #[serde(default)]
    pub api_equivalent_usd: f64,
    /// Parte de `cost_usd` calculada pelo preço do modelo, e não informada pela CLI.
    #[serde(default)]
    pub estimated_usd: f64,
    /// De onde veio a linha: tarefas do av ou sessões locais das CLIs.
    #[serde(default)]
    pub source: UsageSource,
    /// Tokens (entrada + saída) sem custo nem equivalente em API, porque o preço do modelo é
    /// desconhecido. Só as sessões locais, cujo custo é calculado na consulta, preenchem.
    #[serde(default)]
    pub unpriced_tokens: u64,
    /// Provedor registrado na medição do consumo, quando informado.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub provider: Option<String>,
    /// Projeto atribuído ao medir o uso. Ausente em fontes que não capturam atribuição histórica.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub project: Option<crate::store::UsageProject>,
    /// Quem foi contado, só quando o pedido quer (`subjects=true`): a mesma tarefa aparece numa linha por dia, modelo e
    /// provedor, e quem soma linhas precisa dos ids para não contá-la de novo.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub subjects: Option<UsageSubjects>,
}

/// Os ids por trás de `tasks`, `failed` e `cancelled` de um [`UsageRow`]: tarefas ou sessões.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct UsageSubjects {
    pub counted: Vec<String>,
    pub failed: Vec<String>,
    /// Vazio num daemon de antes, que não manda o campo.
    #[serde(default)]
    pub cancelled: Vec<String>,
}

/// Atividade por dia da semana e hora local (`GET /api/stats/hours`): tarefas criadas naquela hora
/// ou, nas sessões locais, sessões que tiveram uso nela.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct HourActivity {
    /// 0 = domingo.
    pub weekday: u8,
    pub hour: u8,
    pub count: u64,
}

/// Origem de uma linha de uso (`GET /api/stats/usage?source=`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts", rename = "UsageRowSource")]
#[serde(rename_all = "snake_case")]
pub enum UsageSource {
    #[default]
    Task,
    Session,
}

/// Quantas vezes um agent chamou uma ferramenta (`GET /api/stats/tools`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct ToolUsage {
    pub agent: AgentKind,
    pub tool: String,
    pub calls: u64,
    /// Tarefas diferentes em que a ferramenta apareceu.
    pub tasks: u64,
}

/// Uso de um preset num período (`GET /api/stats/presets`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct PresetUsage {
    pub preset_id: Uuid,
    pub tasks: u64,
    pub failed: u64,
    pub cost_usd: f64,
    /// Equivalente em API das tarefas feitas em planos por assinatura (não entra em `cost_usd`).
    #[serde(default)]
    pub api_equivalent_usd: f64,
}

/// Início da mensagem de erro de quem passou do tempo máximo (reconhecida por `FailureKind::classify`).
pub const TIMEOUT_MARK: &str = "tempo máximo de";

/// Numa falha, o provedor disse que repetir pode resolver, ou que não resolve (reconhecidas por `FailureKind::classify`).
pub const RETRYABLE_MARK: &str = "tentar de novo pode resolver";
pub const FINAL_MARK: &str = "tentar de novo não resolve";

/// Causa provável de uma falha, reconhecida no texto de erro da CLI.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum FailureKind {
    /// Limite de uso ou de taxa do provedor, ou serviço sobrecarregado: tentar mais tarde.
    RateLimit,
    /// A CLI não está logada ou a chave é inválida.
    Auth,
    /// Sem rede ou o provedor não respondeu.
    Network,
    /// A conversa passou do contexto do modelo.
    Context,
    /// Passou do tempo máximo da tarefa.
    Timeout,
}

impl FailureKind {
    /// Classifica o texto de erro; `None` quando não reconhece nada.
    pub fn classify(text: &str) -> Option<Self> {
        let text = text.to_lowercase();
        let has = |needles: &[&str]| needles.iter().any(|n| text.contains(n));
        // Código HTTP só como número inteiro: `214290 tokens` ou `req_4011` não são 429 nem 401.
        let code = |code: &str| {
            text.match_indices(code).any(|(at, _)| {
                let before = text[..at].chars().next_back();
                let after = text[at + code.len()..].chars().next();
                !before.is_some_and(|c| c.is_ascii_alphanumeric()) && !after.is_some_and(|c| c.is_ascii_alphanumeric())
            })
        };
        // "You've hit your 5-hour limit · resets 11:30am" (Claude Code 2.1.358): o nome da janela fica no meio.
        let hit_limit = text.match_indices("hit your ").any(|(at, start)| {
            let rest = text[at + start.len()..].lines().next().unwrap_or_default();
            rest.split_whitespace().take(5).any(|word| word.trim_matches(|c: char| !c.is_alphanumeric()) == "limit")
        });
        let context = has(&["prompt is too long", "context length", "context window", "context_length", "maximum context"]);
        if text.contains(TIMEOUT_MARK) {
            Some(Self::Timeout)
        } else if context {
            // Antes de limite e login: a mensagem de contexto cita a contagem de tokens, que pode ter `429` dentro.
            Some(Self::Context)
        } else if has(&["rate limit", "rate_limit", "ratelimit", "too many requests", "usage limit", "quota", "overloaded", "limit reached", "limit will reset", "resource_exhausted"]) || hit_limit || code("429") {
            Some(Self::RateLimit)
        } else if has(&["not logged in", "please log in", "please run /login", "unauthorized", "invalid api key", "invalid_api_key", "authentication", "login required", "unauthenticated"]) || code("401") {
            Some(Self::Auth)
        } else if text.contains(FINAL_MARK) {
            // Um certificado recusado também cita a rede, mas repetir dá no mesmo.
            None
        } else if text.contains(RETRYABLE_MARK) || has(&["econnrefused", "enotfound", "network", "connection refused", "connection reset", "fetch failed", "timed out", "getaddrinfo", "dns error"]) {
            Some(Self::Network)
        } else {
            None
        }
    }
}

/// Uso de uma tarefa num modelo (`Task::usage_by_model`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct ModelUsage {
    /// Modelo do turno; vazio quando a CLI não disse.
    pub model: String,
    pub tokens: TokenUsage,
    /// Soma do custo que a CLI informou nesses turnos (Claude Code, Oh My Pi); `None` no Codex.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reported_usd: Option<f64>,
    /// Turnos que usaram o modelo.
    pub turns: u32,
}

/// Tokens de um turno ou somados na tarefa. A entrada inclui o que veio do cache.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct TokenUsage {
    pub input: u64,
    pub output: u64,
    /// Parte da entrada lida do cache (mais barata), quando a CLI informa.
    #[serde(default, skip_serializing_if = "no_tokens")]
    pub cached: u64,
    /// Parte da entrada gravada no cache (no Claude, mais cara que a entrada comum).
    #[serde(default, skip_serializing_if = "no_tokens")]
    pub cache_write: u64,
}

fn no_tokens(n: &u64) -> bool {
    *n == 0
}

impl TokenUsage {
    /// `None` se alguma parte de `base` passa da daqui.
    pub fn checked_sub(self, base: TokenUsage) -> Option<TokenUsage> {
        Some(TokenUsage {
            input: self.input.checked_sub(base.input)?,
            output: self.output.checked_sub(base.output)?,
            cached: self.cached.checked_sub(base.cached)?,
            cache_write: self.cache_write.checked_sub(base.cache_write)?,
        })
    }
}

impl std::ops::Add for TokenUsage {
    type Output = TokenUsage;

    fn add(self, other: TokenUsage) -> TokenUsage {
        TokenUsage {
            input: self.input + other.input,
            output: self.output + other.output,
            cached: self.cached + other.cached,
            cache_write: self.cache_write + other.cache_write,
        }
    }
}

/// Preço de um modelo em dólares por milhão de tokens.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct ModelPrice {
    pub input: f64,
    pub output: f64,
    /// Entrada lida do cache. Sem ele, vale o preço da entrada.
    #[serde(default)]
    pub cached: Option<f64>,
    /// Entrada gravada no cache. Sem ele, vale o preço da entrada.
    #[serde(default)]
    pub cache_write: Option<f64>,
}

impl ModelPrice {
    /// Custo dos tokens com este preço.
    pub fn cost(&self, tokens: &TokenUsage) -> f64 {
        let cached = tokens.cached.min(tokens.input);
        let written = tokens.cache_write.min(tokens.input - cached);
        let fresh = tokens.input - cached - written;
        (fresh as f64 * self.input
            + cached as f64 * self.cached.unwrap_or(self.input)
            + written as f64 * self.cache_write.unwrap_or(self.input)
            + tokens.output as f64 * self.output)
            / 1_000_000.0
    }
}

/// Situação de uma janela de limite de uso.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum LimitStatus {
    Allowed,
    /// A CLI avisou que está perto do limite.
    Warning,
    /// Limite atingido: novos pedidos falham até o reset.
    Rejected,
}

/// Uma janela de limite de um plano por assinatura (ex.: 5 horas, semanal).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct UsageLimit {
    /// `five_hour`, `weekly` ou o nome que a CLI usar para outra janela.
    pub window: String,
    /// Uso da janela, de 0 a 100, quando a CLI informa.
    #[serde(default)]
    pub used_percent: Option<f64>,
    #[serde(default)]
    pub resets_at: Option<DateTime<Utc>>,
    pub status: LimitStatus,
}

/// Últimos limites de uso informados por um agent (`GET /api/limits`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct AgentLimits {
    pub agent: AgentKind,
    /// Conta do Claude Code (nome da pasta de configuração, como `claude-work`); `None` nas outras CLIs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
    pub limits: Vec<UsageLimit>,
    /// Plano da assinatura, quando a CLI informa (`plus`, `pro`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan: Option<String>,
    pub updated_at: DateTime<Utc>,
}
