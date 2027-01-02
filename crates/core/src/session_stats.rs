//! Estatísticas das sessões locais das CLIs (Claude Code, Codex, Oh My Pi): tokens, custo que a CLI
//! informa, mensagens, ferramentas e limites do plano. O arquivo de cada sessão é lido aos poucos (só o
//! que foi acrescentado desde a última leitura) e o resultado vai para o SQLite em baldes por hora e
//! modelo. **Somente leitura** nas pastas das CLIs.
//!
//! `scan` lê só o que cada arquivo ganhou desde a última passada (`session_files`: posição e `ParseState`;
//! baldes por hora e modelo em `session_usage`), deixa de fora as sessões das tarefas do av
//! (`Store::task_session_ids`) e devolve leituras de limite do plano, que `Manager::merge_limits` junta às
//! guardadas. O daemon chama `Manager::scan_sessions` a cada `AV_SESSION_SCAN_SECS`. O histórico
//! durável guarda o custo e seu cursor na transação da leitura; o índice de navegação é descartável.

use std::collections::HashMap;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::model::{AgentKind, MessageOrigin, TokenUsage, UsageLimit};

/// O que precisa sobreviver entre uma leitura e a próxima do mesmo arquivo.
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct ParseState {
    /// Claude: cada bloco da resposta vira uma linha com o mesmo `message.id` e o mesmo `usage`.
    #[serde(default)]
    last_message_id: Option<String>,
    /// Codex: `total_token_usage` é acumulado; guarda o último para tirar a diferença.
    #[serde(default)]
    codex_total: Option<TokenUsage>,
    /// Modelo em uso (Codex: do `turn_context`; Claude e Oh My Pi: da última resposta).
    #[serde(default)]
    pub model: Option<String>,
    /// Plano da assinatura, quando a CLI informa (Codex).
    #[serde(default)]
    pub plan: Option<String>,
    /// Comunicação entre agents: o que espera a outra metade num trecho seguinte.
    #[serde(default)]
    pub comms: crate::comms::CommsState,
    /// Quem fez o último pedido: o uso que vem depois é dele.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<MessageOrigin>,
    /// O arquivo é de um subagente. Sai do caminho a cada leitura.
    #[serde(skip)]
    pub child: bool,
}

/// Soma de uma sessão numa hora (UTC) e num modelo.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct UsageBucket {
    pub tokens: TokenUsage,
    /// Custo que a própria CLI gravou (Oh My Pi): preço de lista, não o que foi cobrado.
    pub cost: f64,
    pub has_cost: bool,
    pub messages: u64,
    pub tool_calls: u64,
    pub tool_errors: u64,
    /// Chamadas por nome de ferramenta (os nomes do Codex são os mesmos das tarefas, ver [`codex_tool`]).
    pub tools: HashMap<String, u64>,
    pub first_at: Option<DateTime<Utc>>,
    pub last_at: Option<DateTime<Utc>>,
}

impl UsageBucket {
    fn touch(&mut self, at: DateTime<Utc>) {
        self.first_at = Some(self.first_at.map_or(at, |f| f.min(at)));
        self.last_at = Some(self.last_at.map_or(at, |l| l.max(at)));
    }

    fn tool(&mut self, name: &str) {
        self.tool_calls += 1;
        *self.tools.entry(name.to_owned()).or_default() += 1;
    }
}

/// Nome de uma ferramenta do Codex no log da sessão, trocado pelo que o `codex exec` mostra nas
/// tarefas (`shell`, `file_change`, `web_search`), para as duas origens somarem juntas.
fn codex_tool(kind: &str, name: Option<&str>) -> String {
    match (kind, name) {
        ("local_shell_call", _) | (_, Some("exec" | "shell" | "shell_command" | "exec_command" | "local_shell" | "container.exec")) => "shell".into(),
        (_, Some("apply_patch")) => "file_change".into(),
        ("web_search_call", _) => "web_search".into(),
        (_, Some(name)) if !name.is_empty() => name.into(),
        _ => kind.into(),
    }
}

/// Agent e conta de uma leitura de limite: a conta separa as pastas do Claude Code
/// ([`crate::sessions::claude_account_of`]); `None` nas outras CLIs.
pub type LimitKey = (AgentKind, Option<String>);

/// Limites do plano vistos numa sessão.
#[derive(Debug, Clone, PartialEq)]
pub struct LimitReading {
    pub at: DateTime<Utc>,
    pub limits: Vec<UsageLimit>,
    pub plan: Option<String>,
}

/// Resultado de um trecho lido: baldes por (hora `AAAA-MM-DDTHH`, modelo) e a leitura de limite mais recente.
#[derive(Debug, Default)]
pub struct Parsed {
    pub buckets: HashMap<(String, String), UsageBucket>,
    pub limits: Option<LimitReading>,
    /// Linhas lidas e as que nenhum parser reconheceu (ver [`crate::formats`]).
    pub tally: crate::formats::Tally,
    /// Subagentes e mensagens entre agents vistos no trecho (ver [`crate::comms`]).
    pub comms: Vec<crate::comms::CommsEvent>,
    pub(crate) usage: Vec<UsageSample>,
}

/// Medição da CLI com posição no trecho lido, para avançar o histórico sem reaplicar linhas.
#[derive(Debug)]
pub(crate) struct UsageSample {
    pub end: u64,
    pub at: DateTime<Utc>,
    pub model: Option<String>,
    pub provider: Option<String>,
    pub plan: Option<String>,
    pub tokens: Option<TokenUsage>,
    pub reported_usd: Option<f64>,
    pub origin: Option<MessageOrigin>,
}

impl Parsed {
    fn measurement(&mut self, at: DateTime<Utc>, state: &ParseState, provider: Option<&str>, tokens: Option<TokenUsage>, reported_usd: Option<f64>) {
        self.usage.push(UsageSample { end: 0, at, model: state.model.clone(), provider: provider.map(str::to_owned),
            plan: state.plan.clone(), tokens, reported_usd, origin: state.origin });
    }

    fn bucket(&mut self, at: DateTime<Utc>, model: Option<&str>) -> &mut UsageBucket {
        let key = (at.format("%Y-%m-%dT%H").to_string(), model.unwrap_or_default().to_owned());
        let bucket = self.buckets.entry(key).or_default();
        bucket.touch(at);
        bucket
    }

    fn limits(&mut self, reading: LimitReading) {
        if self.limits.as_ref().is_none_or(|old| old.at <= reading.at) {
            self.limits = Some(reading);
        }
    }
}

fn timestamp(row: &Value) -> Option<DateTime<Utc>> {
    // O Antigravity grava o horário em `created_at`.
    let ts = row["timestamp"].as_str().or_else(|| row["created_at"].as_str())?;
    DateTime::parse_from_rfc3339(ts).ok().map(|t| t.with_timezone(&Utc))
}

fn model_name(value: &Value) -> Option<String> {
    value.as_str().map(str::trim).filter(|m| !m.is_empty() && !m.starts_with('<')).map(str::to_owned)
}

/// Tipos de linha do log do Claude Code que não trazem uso. Ficam fora da contagem de formato
/// desconhecido; qualquer outro tipo que a leitura não trate aparece como desconhecido.
const CLAUDE_IGNORED: &[&str] = &[
    // Anexos de contexto (arquivos, saída de hooks, lembretes): conteúdo, não uso.
    "attachment",
    // Corpo e formato do pedido à API; os tokens e o modelo vêm da resposta (`assistant`).
    "api-request",
    "api-request-blob",
    "api-request-shape",
    // Provedor e tipo de credencial do pedido.
    "api-request-route",
    // Começo de uma chamada de ferramenta: ela também vem em `assistant`, que é a que conta.
    "call-started",
    // Chamadas e resultados internos do Code Mode, repetidos em `assistant` e `user`: ler os dois contaria em dobro.
    "host-row",
    // Resumo acumulado do custo da sessão. Repetiria o que as respostas já somam.
    "cost-state",
    // Títulos e nome da sessão ou do agent: só aparência.
    "ai-title",
    "custom-title",
    "agent-name",
    "summary",
    // Último prompt e fila de mensagens digitadas: a resposta é que traz o uso.
    "last-prompt",
    "queue-operation",
    // Modo, permissões e estado da interface.
    "mode",
    "permission-mode",
    "repl-mode",
    "atis-latch",
    "session-owner",
    // Conta e organização da sessão, com a data de início.
    "curious-sprout",
    // Quantas permissões foram negadas.
    "denial-counts",
    // Ligação com uma sessão remota.
    "bridge-session",
    // Mensagens do sistema (compactação, avisos, erros de API) sem tokens.
    "system",
    // Histórico de arquivos para desfazer edições.
    "file-history-snapshot",
    "file-history-delta",
    // Metadados de rastreio, ferramentas disponíveis e ligações com outras sessões, PRs e worktrees.
    "data-flow-records",
    "data-flow-incomplete",
    "tools-used",
    "relocated",
    "frame-link",
    "pr-link",
    "derived-from",
    "continued-in",
    "worktree-state",
    "artifact-comment-monitor",
    "artifact-autoreact-ledger",
];

/// Tipos (`tipo` ou `tipo/payload.type`) do log do Codex que não trazem uso.
const CODEX_IGNORED: &[&str] = &[
    // Cabeçalho da sessão (pasta, versão, instruções) e estado do ambiente.
    "session_meta",
    "world_state",
    "inter_agent_communication_metadata",
    "compacted",
    // Uso de cada resposta. Repete o `token_count`, que já traz o total acumulado da sessão.
    "token_usage_record",
    // Conteúdo da conversa: mensagens, raciocínio e a saída das ferramentas (a chamada já foi contada).
    "response_item/message",
    "response_item/reasoning",
    "response_item/agent_message",
    "response_item/function_call_output",
    "response_item/custom_tool_call_output",
    "response_item/additional_tools",
    "response_item/configuration_update",
    // Eventos de interface e marcos do turno; o uso vem do `token_count`.
    "event_msg/item_completed",
    "event_msg/thread_settings_applied",
    "event_msg/task_started",
    "event_msg/task_complete",
    "event_msg/turn_aborted",
    "event_msg/agent_message",
    "event_msg/agent_reasoning",
    "event_msg/user_message",
    "event_msg/exec_command_begin",
    "event_msg/patch_apply_begin",
];

/// Tipos (`tipo` ou `message/papel`) do log do Oh My Pi que não trazem uso.
const OMP_IGNORED: &[&str] = &[
    // Mensagens do usuário e de sistema: o uso vem da resposta do assistente.
    "message/user",
    "message/developer",
    "message/custom",
    "custom_message",
    // Estado da extensão e do editor, mudanças de arquivos e commits.
    "custom",
    "change",
    "commit",
    "call",
    // Cabeçalho, título e configurações da sessão (modelo, nível de raciocínio, plano, modo).
    "session",
    "session_init",
    "title",
    "title_change",
    "model_change",
    "thinking_level_change",
    "service_tier_change",
    "mode_change",
    "credential_pin",
    "ttsr_injection",
    "compaction",
];

/// Lê as linhas completas de `text` (o trecho novo do arquivo) e atualiza `state`.
pub fn parse_lines(agent: AgentKind, text: &str, state: &mut ParseState) -> Parsed {
    let mut out = Parsed::default();
    let mut end = 0;
    for line in text.split_inclusive('\n') {
        end += line.len() as u64;
        let before = out.usage.len();
        let Ok(row) = serde_json::from_str::<Value>(line) else { continue };
        let at = timestamp(&row);
        crate::comms::extract(agent, &row, at, &mut state.comms, &mut out.comms);
        if let Some(origin) = crate::sessions::asked(agent, state.child, &row) {
            state.origin = origin;
        }
        let (unhandled, ignored) = match agent {
            AgentKind::ClaudeCode => (claude_row(&row, at, state, &mut out), CLAUDE_IGNORED),
            AgentKind::Codex => (codex_row(&row, at, state, &mut out), CODEX_IGNORED),
            AgentKind::Omp => (omp_row(&row, at, state, &mut out), OMP_IGNORED),
            AgentKind::Agy => (agy_row(&row, at, state, &mut out), AGY_IGNORED),
        };
        for sample in &mut out.usage[before..] { sample.end = end; }
        out.tally.line(unhandled, ignored);
    }
    out
}

/// Lê uma linha do Claude Code. Devolve o nome do tipo quando não é uma linha que traga uso.
fn claude_row(row: &Value, at: Option<DateTime<Utc>>, state: &mut ParseState, out: &mut Parsed) -> Option<String> {
    let message = &row["message"];
    match row["type"].as_str() {
        Some("assistant") => {
            let at = at?;
            if let Some(model) = model_name(&message["model"]) {
                state.model = Some(model);
            }
            let model = state.model.clone();
            let id = message["id"].as_str().map(str::to_owned);
            // Code Mode: a chamada feita de dentro do script vem numa linha `isVirtual`, com id próprio e uso
            // zero. Não é resposta, e não pode tomar o lugar do último id: a resposta somaria duas vezes.
            let inner = row["isVirtual"] == true;
            // `<synthetic>`: linha que a própria CLI escreve ("API Error…", "No response requested."), com uso zerado.
            // Não é resposta do modelo e não conta como mensagem (o aviso de cota dela ainda vale, lá embaixo).
            let synthetic = message["model"].as_str().is_some_and(|m| m.starts_with('<'));
            let new_message = !inner && !synthetic && (id.is_none() || id != state.last_message_id);
            let bucket = out.bucket(at, model.as_deref());
            for part in message["content"].as_array().into_iter().flatten().filter(|p| p["type"] == "tool_use") {
                let name = part["name"].as_str().unwrap_or("tool");
                // `REPL` e `Poll` só embrulham as chamadas do script, que já contam nas linhas delas.
                if !matches!(name, "REPL" | "Poll") {
                    bucket.tool(name);
                }
            }
            if new_message && let Some(tokens) = claude_tokens(&message["usage"]) {
                bucket.tokens = bucket.tokens + tokens;
                bucket.messages += 1;
                out.measurement(at, state, None, Some(tokens), None);
            }
            if id.is_some() && !inner {
                state.last_message_id = id;
            }
            let quota = if row["quotaLimits"].is_object() { &row["quotaLimits"] } else { &row["apiErrorParams"]["rate_limit_info"] };
            if quota.is_object() {
                let limits = crate::adapters::claude_limits(quota);
                if !limits.is_empty() {
                    out.limits(LimitReading { at, limits, plan: None });
                }
            }
        }
        Some("user") => {
            let at = at?;
            let errors = message["content"].as_array().map_or(0, |parts| {
                parts.iter().filter(|p| p["type"] == "tool_result" && p["is_error"] == true).count() as u64
            });
            if errors > 0 {
                let model = state.model.clone();
                out.bucket(at, model.as_deref()).tool_errors += errors;
            }
        }
        _ => return Some(crate::formats::type_name(&row["type"])),
    }
    None
}

fn claude_tokens(usage: &Value) -> Option<TokenUsage> {
    let input = usage["input_tokens"].as_u64()?;
    let cached = usage["cache_read_input_tokens"].as_u64().unwrap_or(0);
    let cache_write = usage["cache_creation_input_tokens"].as_u64().unwrap_or(0);
    Some(TokenUsage { input: input + cached + cache_write, output: usage["output_tokens"].as_u64().unwrap_or(0), cached, cache_write })
}

/// Nome de uma linha do Codex: `tipo/payload.type` para os tipos que embrulham outros.
fn codex_name(row: &Value) -> String {
    let kind = crate::formats::type_name(&row["type"]);
    match row["type"].as_str() {
        Some("event_msg" | "response_item") => format!("{kind}/{}", crate::formats::type_name(&row["payload"]["type"])),
        _ => kind,
    }
}

/// Lê uma linha do Codex. Devolve o nome do tipo quando não é uma linha que traga uso.
fn codex_row(row: &Value, at: Option<DateTime<Utc>>, state: &mut ParseState, out: &mut Parsed) -> Option<String> {
    let payload = &row["payload"];
    match (row["type"].as_str(), payload["type"].as_str()) {
        (Some("turn_context"), _) => {
            if let Some(model) = model_name(&payload["model"]) {
                state.model = Some(model);
            }
        }
        (Some("event_msg"), Some("token_count")) => {
            let at = at?;
            let limits = &payload["rate_limits"];
            let plan = limits["plan_type"].as_str().filter(|p| !p.is_empty()).map(str::to_owned);
            if plan.is_some() {
                state.plan.clone_from(&plan);
            }
            let total = &payload["info"]["total_token_usage"];
            if let Some(input) = total["input_tokens"].as_u64() {
                let now = TokenUsage {
                    input,
                    output: total["output_tokens"].as_u64().unwrap_or(0),
                    cached: total["cached_input_tokens"].as_u64().unwrap_or(0),
                    cache_write: total["cache_write_input_tokens"].as_u64().unwrap_or(0),
                };
                // O total só cresce; se diminuir, a contagem recomeçou.
                let before = state.codex_total.filter(|b| b.input <= now.input && b.output <= now.output).unwrap_or_default();
                let delta = TokenUsage {
                    input: now.input - before.input,
                    output: now.output - before.output,
                    cached: now.cached.saturating_sub(before.cached),
                    cache_write: now.cache_write.saturating_sub(before.cache_write),
                };
                state.codex_total = Some(now);
                if delta != TokenUsage::default() {
                    let model = state.model.clone();
                    let bucket = out.bucket(at, model.as_deref());
                    bucket.tokens = bucket.tokens + delta;
                    bucket.messages += 1;
                    out.measurement(at, state, None, Some(delta), None);
                }
            }
            if let Some(list) = crate::sessions::parse_codex_limits(limits) {
                out.limits(LimitReading { at, limits: list, plan });
            }
        }
        (Some("event_msg"), Some("exec_command_end")) => {
            if payload["exit_code"].as_i64().is_some_and(|c| c != 0) {
                let model = state.model.clone();
                out.bucket(at?, model.as_deref()).tool_errors += 1;
            }
        }
        // O formato atual: o comando, a edição ou a chamada de MCP que acabou vem como item, com o estado.
        (Some("event_msg"), Some("item_completed")) => {
            let item = &payload["item"];
            if item["status"] == "failed" && matches!(item["type"].as_str(), Some("CommandExecution" | "FileChange" | "McpToolCall")) {
                let model = state.model.clone();
                out.bucket(at?, model.as_deref()).tool_errors += 1;
            }
        }
        (Some("event_msg"), Some("patch_apply_end")) => {
            if payload["success"] == false {
                let model = state.model.clone();
                out.bucket(at?, model.as_deref()).tool_errors += 1;
            }
        }
        (Some("response_item"), Some(kind @ ("function_call" | "custom_tool_call" | "local_shell_call" | "web_search_call"))) => {
            let model = state.model.clone();
            out.bucket(at?, model.as_deref()).tool(&codex_tool(kind, payload["name"].as_str()));
        }
        _ => return Some(codex_name(row)),
    }
    None
}

/// Lê uma linha do Oh My Pi. Devolve o nome do tipo quando não é uma linha que traga uso.
fn omp_row(row: &Value, at: Option<DateTime<Utc>>, state: &mut ParseState, out: &mut Parsed) -> Option<String> {
    if row["type"] != "message" {
        return Some(crate::formats::type_name(&row["type"]));
    }
    let message = &row["message"];
    match message["role"].as_str() {
        Some("assistant") => {
            let at = at?;
            if let Some(model) = model_name(&message["model"]) {
                state.model = Some(model);
            }
            let model = state.model.clone();
            let usage = &message["usage"];
            let bucket = out.bucket(at, model.as_deref());
            for part in message["content"].as_array().into_iter().flatten().filter(|p| p["type"] == "toolCall") {
                bucket.tool(part["name"].as_str().unwrap_or("tool"));
            }
            bucket.messages += 1;
            let tokens = usage["input"].as_u64().map(|input| {
                let cached = usage["cacheRead"].as_u64().unwrap_or(0);
                let cache_write = usage["cacheWrite"].as_u64().unwrap_or(0);
                TokenUsage { input: input + cached + cache_write, output: usage["output"].as_u64().unwrap_or(0), cached, cache_write }
            });
            if let Some(tokens) = tokens { bucket.tokens = bucket.tokens + tokens; }
            let reported = usage["cost"]["total"].as_f64();
            if let Some(cost) = reported {
                bucket.cost += cost;
                bucket.has_cost = true;
            }
            if tokens.is_some() || reported.is_some() {
                out.measurement(at, state, message["provider"].as_str(), tokens, reported);
            }
        }
        Some("toolResult") => {
            if message["isError"] == true {
                let model = state.model.clone();
                out.bucket(at?, model.as_deref()).tool_errors += 1;
            }
        }
        _ => return Some(format!("message/{}", crate::formats::type_name(&message["role"]))),
    }
    None
}

/// Tipos do transcript do Antigravity (`brain/<id>/.system_generated/logs/transcript.jsonl`) que não trazem uso.
const AGY_IGNORED: &[&str] = &[
    // O pedido do usuário e o aviso do sistema no começo do turno: o uso vem da resposta do modelo.
    "USER_INPUT",
    "SYSTEM_MESSAGE",
];

/// Lê uma linha do transcript do Antigravity: o `PLANNER_RESPONSE` traz modelo, tokens do passo e as chamadas de
/// ferramenta; o `GENERIC` é a saída de uma ferramenta (com `status: ERROR` quando falhou).
fn agy_row(row: &Value, at: Option<DateTime<Utc>>, state: &mut ParseState, out: &mut Parsed) -> Option<String> {
    match row["type"].as_str() {
        Some("PLANNER_RESPONSE") => {
            let at = at?;
            if let Some(model) = model_name(&row["model"]) {
                state.model = Some(model);
            }
            let model = state.model.clone();
            let bucket = out.bucket(at, model.as_deref());
            for call in row["tool_calls"].as_array().into_iter().flatten() {
                bucket.tool(call["name"].as_str().unwrap_or("tool"));
            }
            bucket.messages += 1;
            let tokens = crate::adapters::agy::agy_tokens(row);
            if let Some(tokens) = tokens {
                bucket.tokens = bucket.tokens + tokens;
                out.measurement(at, state, None, Some(tokens), None);
            }
        }
        Some("GENERIC") => {
            if row["status"] == "ERROR" {
                let model = state.model.clone();
                out.bucket(at?, model.as_deref()).tool_errors += 1;
            }
        }
        _ => return Some(crate::formats::type_name(&row["type"])),
    }
    None
}

/// Estatísticas de uma sessão já indexada (`GET /api/sessions/stats`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct SessionStats {
    pub agent: AgentKind,
    pub id: String,
    /// Do mais usado (mais tokens) ao menos usado.
    pub models: Vec<String>,
    pub tokens: TokenUsage,
    /// Gasto: informado pela CLI ou estimado pelos tokens.
    pub cost_usd: Option<f64>,
    pub cost_estimated: bool,
    /// Plano por assinatura: quanto custaria pela API. Não é gasto.
    pub api_equivalent_usd: Option<f64>,
    pub plan: Option<String>,
    pub messages: u64,
    pub tool_calls: u64,
    pub tool_errors: u64,
    pub first_at: Option<DateTime<Utc>>,
    pub last_at: Option<DateTime<Utc>>,
}

/// Estado informado pelo hook da sessão local.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum SessionPhase {
    Waiting,
    Running,
    /// O turno acabou, mas há subagents em segundo plano trabalhando ([`ActiveSession::background_subagents`]).
    Background,
    Ended,
}

/// Sessão observada pelo hook ou com o arquivo mexido há pouco (`GET /api/sessions/active`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct ActiveSession {
    pub agent: AgentKind,
    pub id: String,
    pub cwd: Option<String>,
    pub title: Option<String>,
    pub last_event_at: DateTime<Utc>,
    /// Último modelo usado na sessão (pelo índice).
    #[serde(default)]
    pub model: Option<String>,
    /// Primeiro evento da sessão (pelo índice).
    #[serde(default)]
    pub started_at: Option<DateTime<Utc>>,
    /// Até [`crate::sessions::ACTIVE_LINES`] últimas linhas da conversa, em ordem cronológica.
    #[serde(default)]
    pub recent: Vec<ActiveLine>,
    /// Tarefa do av dona da sessão ([`crate::Store::session_task_ids`]).
    #[serde(default)]
    pub task_id: Option<String>,
    /// Sessões filhas (subagentes, teammates, workers, de qualquer nível) mexidas na mesma janela, da
    /// mais recente para a mais antiga, no máximo [`ACTIVE_CHILDREN`]. Uma filha ativa mantém a mãe na
    /// lista mesmo com o arquivo da mãe parado.
    #[serde(default)]
    pub children: Vec<ActiveChild>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase: Option<SessionPhase>,
    /// Quantos subagents rodavam em segundo plano no fim do último turno; só com `phase` em `background`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background_subagents: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub desktop: Option<crate::sessions::ClaudeDesktop>,
    /// Arquivo da sessão, para ler as últimas linhas; não sai na API.
    #[serde(skip)]
    pub path: Option<String>,
}

/// Quantas sessões filhas uma sessão ativa lista.
pub const ACTIVE_CHILDREN: usize = 12;

/// Sessão filha de uma sessão ativa (mesmo agent da mãe).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct ActiveChild {
    pub id: String,
    pub title: Option<String>,
    pub last_event_at: DateTime<Utc>,
    /// Último modelo usado pela filha (pelo índice).
    #[serde(default)]
    pub model: Option<String>,
    /// Primeiro evento da filha (pelo índice).
    #[serde(default)]
    pub started_at: Option<DateTime<Utc>>,
    /// Últimas linhas da conversa da filha, como em [`ActiveSession::recent`].
    #[serde(default)]
    pub recent: Vec<ActiveLine>,
    /// Arquivo e pasta da filha, para ler as últimas linhas; não saem na API.
    #[serde(skip)]
    pub path: Option<String>,
    #[serde(skip)]
    pub cwd: Option<String>,
}

/// Tipo de uma linha recente de uma sessão ativa.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum ActiveLineKind {
    User,
    Agent,
    Tool,
    Error,
}

/// Linha recente de uma sessão ativa: texto curto, numa linha só.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct ActiveLine {
    pub kind: ActiveLineKind,
    pub text: String,
    #[serde(default)]
    pub at: Option<DateTime<Utc>>,
}

/// Resultado de uma passada do indexador (`POST /api/sessions/scan`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ScanReport {
    /// Sessões dentro dos projetos que o indexador olhou.
    pub files: usize,
    /// Sessões com conteúdo novo nesta passada.
    pub updated: usize,
    /// Quais sessões ganharam conteúdo (o aviso [`crate::BusMessage::SessionsChanged`]); não sai na API.
    #[serde(skip)]
    pub changed: Vec<crate::model::SessionRef>,
}

/// O que uma passada do indexador devolve: o relatório, a leitura de limite mais recente de cada agent
/// (e conta do Claude) e a contagem de linhas lidas (formato) por agent.
pub type ScanOutput = (ScanReport, HashMap<LimitKey, LimitReading>, HashMap<AgentKind, crate::formats::Tally>);

/// Maior trecho lido de uma vez; arquivos grandes são lidos em vários.
const CHUNK_BYTES: usize = 8 * 1024 * 1024;

/// Uma passada do indexador: lê o que cada sessão dos `projects` ganhou desde a última vez e grava.
/// Sessões de tarefas do av (`task_sessions`) ficam de fora, porque já contam como tarefa. Devolve
/// a leitura de limite mais recente de cada agent e a contagem de linhas lidas (formato) por agent.
#[cfg(test)]
pub fn scan(
    store: &crate::Store,
    homes: &crate::sessions::Homes,
    projects: Vec<String>,
    task_sessions: &std::collections::HashSet<String>,
) -> anyhow::Result<ScanOutput> {
    let pricing = store.history_session_pricing()?;
    scan_priced(store, homes, projects, task_sessions, &pricing)
}

pub(crate) fn scan_priced(
    store: &crate::Store,
    homes: &crate::sessions::Homes,
    projects: Vec<String>,
    task_sessions: &std::collections::HashSet<String>,
    pricing: &crate::store::SessionPricing,
) -> anyhow::Result<ScanOutput> {
    let sessions = crate::sessions::indexable_sessions(homes, projects);
    let parents: HashMap<(AgentKind, &str), &str> = sessions
        .iter()
        .filter_map(|s| Some(((s.agent, s.id.as_str()), s.parent.as_deref()?)))
        .collect();
    let roots: Vec<Option<String>> = sessions.iter().map(|s| root_of(&parents, s.agent, s.parent.as_deref())).collect();
    index(store, sessions.into_iter().zip(roots), task_sessions, pricing)
}

/// Passada curta do laço quente: só as sessões já indexadas com o arquivo mexido a partir de
/// `since_mtime` e as filhas delas ([`crate::Store::hot_session_files`]). Faz um `stat` de cada uma e
/// relê (pelo mesmo caminho do [`scan`]) só as que mudaram de tamanho ou horário; `task_sessions` só
/// é chamado quando alguma mudou. Sessão nova fica para a passada completa, que acha os arquivos.
#[cfg(test)]
pub fn scan_hot(
    store: &crate::Store,
    projects: &[String],
    since_mtime: i64,
    task_sessions: impl FnOnce() -> anyhow::Result<std::collections::HashSet<String>>,
) -> anyhow::Result<ScanOutput> {
    let pricing = store.history_session_pricing()?;
    scan_hot_priced(store, projects, since_mtime, task_sessions, &pricing)
}

pub(crate) fn scan_hot_priced(
    store: &crate::Store,
    projects: &[String],
    since_mtime: i64,
    task_sessions: impl FnOnce() -> anyhow::Result<std::collections::HashSet<String>>,
    pricing: &crate::store::SessionPricing,
) -> anyhow::Result<ScanOutput> {
    let changed: Vec<_> = store
        .hot_session_files(since_mtime)?
        .into_iter()
        // Sessão já indexada sem `cwd` não tem como ser conferida e continua no laço quente.
        .filter(|f| f.cwd.as_deref().is_none_or(|cwd| crate::sessions::inside_projects(cwd, projects)))
        .filter(|f| std::fs::metadata(&f.path).is_ok_and(|m| m.len() != f.size || mtime_secs(&m) != f.mtime))
        .collect();
    if changed.is_empty() {
        return Ok(Default::default());
    }
    let task_sessions = task_sessions()?;
    let sessions = changed.into_iter().map(|f| {
        let session = crate::sessions::IndexableSession { agent: f.agent, id: f.id, path: f.path, cwd: f.cwd, title: f.title, parent: f.parent };
        (session, f.root)
    });
    index(store, sessions, &task_sessions, pricing)
}

/// Horário de modificação em segundos desde a época (0 quando o sistema não informa).
fn mtime_secs(meta: &std::fs::Metadata) -> i64 {
    meta.modified()
        .ok()
        .and_then(|m| m.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs() as i64)
}

/// Lê o que cada sessão (com a raiz dela) ganhou desde a última leitura e grava.
fn index(
    store: &crate::Store,
    sessions: impl IntoIterator<Item = (crate::sessions::IndexableSession, Option<String>)>,
    task_sessions: &std::collections::HashSet<String>,
    pricing: &crate::store::SessionPricing,
) -> anyhow::Result<ScanOutput> {
    let mut run = Indexing { store, task_sessions, pricing, report: ScanReport::default(), limits: HashMap::new(), tallies: HashMap::new() };
    for (session, root) in sessions {
        run.report.files += 1;
        if let Err(e) = run.file(&session, root) {
            // Um arquivo sem permissão ou trocado no meio da leitura fica para a próxima passada, sem parar as outras.
            if e.downcast_ref::<std::io::Error>().is_none() {
                return Err(e);
            }
            tracing::warn!("não deu para ler a sessão {}: {e}", session.path.display());
        }
    }
    Ok((run.report, run.limits, run.tallies))
}

/// Uma passada do indexador em andamento.
struct Indexing<'a> {
    store: &'a crate::Store,
    task_sessions: &'a std::collections::HashSet<String>,
    pricing: &'a crate::store::SessionPricing,
    report: ScanReport,
    limits: HashMap<LimitKey, LimitReading>,
    tallies: HashMap<AgentKind, crate::formats::Tally>,
}

impl Indexing<'_> {
    fn file(&mut self, session: &crate::sessions::IndexableSession, root: Option<String>) -> anyhow::Result<()> {
        use std::io::{Read, Seek, SeekFrom};

        let Ok(meta) = std::fs::metadata(&session.path) else { return Ok(()) };
        let size = meta.len();
        let mtime = mtime_secs(&meta);
        let path = session.path.display().to_string();
        // O subagente (e o neto) de uma tarefa do av já conta na tarefa, como ela.
        let skipped = [Some(&session.id), session.parent.as_ref(), root.as_ref()]
            .into_iter()
            .any(|id| id.is_some_and(|id| self.task_sessions.contains(id)));
        let parent = session.parent.clone();
        let previous = self.store.session_file(session.agent, &session.id)?;
        let unchanged = |p: &SessionFile| p.path == path && p.size == size && p.mtime == mtime && p.skipped == skipped && p.parent == parent;
        if previous.as_ref().is_some_and(|p| unchanged(p) && p.root == root) {
            return self.store.keep_session_title(session.agent, &session.id, session.title.as_deref());
        }
        let (cwd, title) = (session.cwd.as_deref(), session.title.as_deref());
        let mut handle = std::fs::File::open(&session.path)?;
        let cursor = self.store.history_session_cursor(session.agent, &session.id)?;
        let mut history_offset = cursor.as_ref().map_or(0, |c| c.offset);
        let mut history_valid = history_offset <= size;
        let mut legacy_baseline = None;
        let mut reject_legacy = false;
        if let Some(c) = cursor.as_ref().filter(|c| c.offset > 0 && history_valid) {
            if let Some(expected) = &c.fingerprint {
                history_valid = &fingerprint(&handle, c.offset)? == expected;
            } else if previous.as_ref().is_none_or(|p| p.path != path || p.offset != c.offset || p.size > size) {
                // O índice legado não guardava o digest. Só aceita horários posteriores ao último
                // conhecido se a identidade do trecho antigo não puder ser confirmada pelo índice.
                legacy_baseline = c.last_at;
                reject_legacy = c.last_at.is_none();
            } else {
                legacy_baseline = c.last_at;
            }
        }
        let mut reset = previous.as_ref().is_none_or(|p| p.path != path || p.skipped != skipped || size < p.offset || p.parent != parent
            || (size == p.size && mtime != p.mtime) || (!history_valid && p.offset <= size && p.offset == history_offset)
            || (history_valid && p.offset > history_offset));
        // Prefixo que não confere (log truncado ou reescrito): o que foi gravado fica, e o cursor
        // recomeça do início com um piso de horário (`floor`), que vale para esta e as próximas leituras.
        if !history_valid && cursor.is_some() {
            self.store.rebase_history_session_cursor(session.agent, &session.id)?;
            history_offset = 0;
            history_valid = true;
            legacy_baseline = None;
            reject_legacy = false;
        }
        let mut file = match previous {
            Some(p) if !reset => SessionFile { size, mtime, root, ..p },
            _ => SessionFile { path, size, mtime, offset: 0, state: ParseState::default(), skipped, parent: parent.clone(), root },
        };
        file.state.child = crate::sessions::is_child_file(session.agent, &session.path);
        // Os arquivos ao lado do transcript de um filho (o `.meta.json` do Claude) mudam junto com
        // ele; relidos a cada mudança (a chave única de `child_of` em `comms_events` evita repetir).
        let mut sidecar = parent.as_deref().map(|p| crate::comms::sidecar(session.agent, &session.path, p)).unwrap_or_default();
        // Arquivo novo (ou relido do zero) e os arquivos ao lado mudam o que as telas mostram mesmo sem linha nova.
        let news = reset || !sidecar.is_empty();
        handle.seek(SeekFrom::Start(file.offset))?;
        let mut pending: Vec<u8> = Vec::new();
        let mut buf = vec![0; CHUNK_BYTES];
        let mut saved = false;
        let mut talked = false;
        loop {
            let read = match handle.read(&mut buf) {
                Ok(read) => read,
                // O que já foi gravado desta vez ainda é avisado; o resto fica para a próxima passada.
                Err(_) if saved => break,
                Err(e) => return Err(e.into()),
            };
            if read == 0 {
                break;
            }
            pending.extend_from_slice(&buf[..read]);
            // Só linhas completas: a última pode estar sendo escrita agora.
            let Some(end) = pending.iter().rposition(|b| *b == b'\n') else { continue };
            let text = String::from_utf8_lossy(&pending[..=end]);
            // A posição refere-se a bytes do arquivo, não ao texto após substituição de UTF-8 inválido.
            let valid_utf8 = matches!(text, std::borrow::Cow::Borrowed(_));
            let mut parsed = parse_lines(session.agent, &text, &mut file.state);
            self.tallies.entry(session.agent).or_default().merge(std::mem::take(&mut parsed.tally));
            talked |= skipped && parent.is_none() && parsed.comms.iter().any(|e| e.between_sessions(session.agent));
            let chunk_at = file.offset;
            file.offset += (end + 1) as u64;
            sidecar.append(&mut parsed.comms);
            let update = if history_valid && file.offset > history_offset {
                Some((self.pricing, crate::store::SessionUpdate { expected_offset: history_offset, fingerprint: fingerprint(&handle, file.offset)?,
                    after_legacy: legacy_baseline, reject_legacy, chunk_at, samples: if valid_utf8 { &parsed.usage } else { &[] } }))
            } else {
                None
            };
            let updated_history = update.is_some();
            self.store.save_indexed_session_chunk(session.agent, &session.id, cwd, title, &file, reset, &parsed.buckets, &sidecar, update)?;
            if updated_history {
                history_offset = file.offset;
                legacy_baseline = None;
                reject_legacy = false;
            }
            pending.drain(..=end);
            sidecar.clear();
            reset = false;
            saved = true;
            if let Some(reading) = parsed.limits {
                let account = (session.agent == AgentKind::ClaudeCode).then(|| crate::sessions::claude_account_of(&session.path)).flatten();
                let key = (session.agent, account);
                if self.limits.get(&key).is_none_or(|old| old.at < reading.at) {
                    self.limits.insert(key, reading);
                }
            }
        }
        if !saved {
            // Nada completo para ler ainda; registra o arquivo (ou a raiz nova) para a próxima passada não o abrir de novo.
            self.store.save_session_chunk(session.agent, &session.id, cwd, title, &file, reset, &HashMap::new(), &sidecar)?;
        }
        // A sessão de execução tem histórico próprio e só produz aviso quando troca mensagem com outra.
        self.report.updated += usize::from(!skipped);
        if talked || (!skipped && (saved || news)) {
            self.report.changed.push(crate::model::SessionRef { agent: session.agent, id: session.id.clone(), root: file.root.clone() });
        }
        Ok(())
    }
}

/// Lê `buf` inteiro a partir de `offset` sem mexer na posição de leitura de `handle`: quem chama
/// continua lendo o arquivo em sequência depois.
#[cfg(unix)]
fn read_exact_at(handle: &std::fs::File, buf: &mut [u8], offset: u64) -> std::io::Result<()> {
    std::os::unix::fs::FileExt::read_exact_at(handle, buf, offset)
}

/// No Windows `seek_read` move a posição do handle; ela volta ao que era no fim.
#[cfg(windows)]
fn read_exact_at(mut handle: &std::fs::File, buf: &mut [u8], offset: u64) -> std::io::Result<()> {
    use std::io::{ErrorKind, Seek, SeekFrom};
    use std::os::windows::fs::FileExt;

    let position = handle.stream_position()?;
    let mut done = 0;
    let result = loop {
        if done == buf.len() {
            break Ok(());
        }
        match handle.seek_read(&mut buf[done..], offset + done as u64) {
            Ok(0) => break Err(ErrorKind::UnexpectedEof.into()),
            Ok(read) => done += read,
            Err(err) if err.kind() == ErrorKind::Interrupted => {}
            Err(err) => break Err(err),
        }
    };
    handle.seek(SeekFrom::Start(position))?;
    result
}

/// As medições do começo do arquivo até `offset`, o que o histórico já contou, e quem fez o último pedido dele. `None`: o arquivo não é
/// mais o que foi contado.
pub(crate) fn read_counted(path: &std::path::Path, agent: AgentKind, offset: u64, expected: Option<&str>) -> std::io::Result<Option<(Vec<UsageSample>, Option<MessageOrigin>)>> {
    use std::io::Read;
    let handle = std::fs::File::open(path)?;
    if handle.metadata()?.len() < offset || expected.is_some_and(|expected| fingerprint(&handle, offset).is_ok_and(|now| now != expected)) {
        return Ok(None);
    }
    let mut state = ParseState { child: crate::sessions::is_child_file(agent, path), ..Default::default() };
    let (mut samples, mut pending, mut buf) = (Vec::new(), Vec::new(), vec![0; CHUNK_BYTES]);
    let mut counted = handle.take(offset);
    loop {
        let read = counted.read(&mut buf)?;
        if read == 0 {
            return Ok(Some((samples, state.origin)));
        }
        pending.extend_from_slice(&buf[..read]);
        let Some(end) = pending.iter().rposition(|b| *b == b'\n') else { continue };
        samples.append(&mut parse_lines(agent, &String::from_utf8_lossy(&pending[..=end]), &mut state).usage);
        pending.drain(..=end);
    }
}

/// Janela inicial e final do prefixo confirmado. Identifica a continuação após reset do cache ou
/// renomeação, sem guardar caminho nem conteúdo do arquivo e sem reler logs inteiros a cada append.
pub(crate) fn fingerprint(handle: &std::fs::File, offset: u64) -> std::io::Result<String> {
    use sha2::{Digest, Sha256};

    let mut buf = [0; 4096];
    let len = offset.min(buf.len() as u64) as usize;
    let mut digest = Sha256::new();
    read_exact_at(handle, &mut buf[..len], 0)?;
    digest.update(&buf[..len]);
    if offset > len as u64 {
        read_exact_at(handle, &mut buf[..len], offset - len as u64)?;
        digest.update(&buf[..len]);
    }
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut text = String::with_capacity(64);
    for b in digest.finalize() {
        text.push(HEX[(b >> 4) as usize] as char);
        text.push(HEX[(b & 15) as usize] as char);
    }
    Ok(text)
}

use crate::store::SessionFile;

/// Raiz de uma sessão filha: sobe pelos pais da passada até o ancestral mais alto conhecido (um pai
/// fora da lista para a subida nele). `None` quando a sessão não tem pai; num ciclo, fica no pai.
fn root_of(parents: &HashMap<(AgentKind, &str), &str>, agent: AgentKind, parent: Option<&str>) -> Option<String> {
    let first = parent?;
    let mut top = first;
    let mut seen = std::collections::HashSet::from([first]);
    while let Some(&up) = parents.get(&(agent, top)) {
        if !seen.insert(up) {
            return Some(first.to_owned());
        }
        top = up;
    }
    Some(top.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn total(parsed: &Parsed) -> UsageBucket {
        let mut sum = UsageBucket::default();
        for b in parsed.buckets.values() {
            sum.tokens = sum.tokens + b.tokens;
            sum.cost += b.cost;
            sum.messages += b.messages;
            sum.tool_calls += b.tool_calls;
            sum.tool_errors += b.tool_errors;
        }
        sum
    }

    #[test]
    fn claude_conta_cada_resposta_uma_vez_e_os_erros_de_ferramenta() {
        let text = [
            r#"{"type":"assistant","timestamp":"2026-11-24T10:00:00Z","message":{"id":"m1","model":"claude-opus-5-5","content":[{"type":"text","text":"oi"}],"usage":{"input_tokens":2,"cache_read_input_tokens":100,"cache_creation_input_tokens":50,"output_tokens":10}}}"#,
            r#"{"type":"assistant","timestamp":"2026-11-24T10:00:01Z","message":{"id":"m1","model":"claude-opus-5-5","content":[{"type":"tool_use","id":"t1","name":"Bash","input":{}}],"usage":{"input_tokens":2,"cache_read_input_tokens":100,"cache_creation_input_tokens":50,"output_tokens":10}}}"#,
            r#"{"type":"user","timestamp":"2026-11-24T10:00:02Z","message":{"content":[{"type":"tool_result","tool_use_id":"t1","is_error":true,"content":"falhou"}]}}"#,
            r#"{"type":"assistant","timestamp":"2026-11-24T11:30:00Z","isSidechain":true,"message":{"id":"m2","model":"claude-haiku-5-5","content":[],"usage":{"input_tokens":5,"output_tokens":1}}}"#,
            r#"{"type":"assistant","timestamp":"2026-11-24T11:31:00Z","message":{"id":"m3","model":"<synthetic>","content":[],"usage":{"input_tokens":0,"output_tokens":0}},"quotaLimits":{"status":"rejected","resetsAt":1795511400,"rateLimitType":"five_hour"}}"#,
            "linha quebrada",
        ]
        .join("\n");
        let mut state = ParseState::default();
        let parsed = parse_lines(AgentKind::ClaudeCode, &text, &mut state);
        let sum = total(&parsed);
        assert_eq!(sum.tokens, TokenUsage { input: 157, output: 11, cached: 100, cache_write: 50 });
        assert_eq!((sum.messages, sum.tool_calls, sum.tool_errors), (2, 1, 1));
        let opus = &parsed.buckets[&("2026-11-24T10".to_owned(), "claude-opus-5-5".to_owned())];
        assert_eq!(opus.tokens.input, 152);
        assert_eq!(opus.tools, HashMap::from([("Bash".to_owned(), 1)]));
        assert!(parsed.buckets.contains_key(&("2026-11-24T11".to_owned(), "claude-haiku-5-5".to_owned())));
        let limits = parsed.limits.unwrap();
        assert_eq!(limits.limits[0].status, crate::model::LimitStatus::Rejected);

        // O trecho seguinte repete a última resposta (mesmo id): não soma de novo.
        let again = r#"{"type":"assistant","timestamp":"2026-11-24T11:31:05Z","message":{"id":"m3","model":"claude-haiku-5-5","content":[],"usage":{"input_tokens":5,"output_tokens":1}}}"#;
        assert_eq!(total(&parse_lines(AgentKind::ClaudeCode, again, &mut state)).messages, 0);
    }

    #[test]
    fn code_mode_conta_as_chamadas_do_script_sem_inflar_as_mensagens() {
        let real = |block: &str| format!(r#"{{"type":"assistant","timestamp":"2026-11-30T05:44:50Z","message":{{"id":"m1","model":"claude-opus-5-5","content":[{block}],"usage":{{"input_tokens":2,"output_tokens":10}}}}}}"#);
        let inner = |id: &str, name: &str| format!(r#"{{"type":"assistant","isVirtual":true,"timestamp":"2026-11-30T05:44:53Z","message":{{"id":"{id}","model":"<synthetic>","content":[{{"type":"tool_use","id":"repl_{id}","name":"{name}","input":{{}}}}],"usage":{{"input_tokens":0,"output_tokens":0}}}}}}"#);
        let text = [
            real(r#"{"type":"tool_use","id":"t1","name":"REPL","input":{"code":"1"}}"#),
            inner("v1", "Bash"),
            inner("v2", "Read"),
            // A mesma resposta continua depois das linhas virtuais: não soma de novo.
            real(r#"{"type":"tool_use","id":"t2","name":"Poll","input":{}}"#),
        ].join("\n");
        let mut state = ParseState::default();
        let parsed = parse_lines(AgentKind::ClaudeCode, &text, &mut state);
        let sum = total(&parsed);
        assert_eq!((sum.messages, sum.tool_calls), (1, 2));
        assert_eq!((sum.tokens.input, sum.tokens.output), (2, 10));
        assert_eq!(parsed.usage.len(), 1);
        assert_eq!(state.model.as_deref(), Some("claude-opus-5-5"));
    }

    #[test]
    fn codex_soma_a_diferenca_do_total_e_le_plano_e_limites() {
        let text = [
            r#"{"timestamp":"2026-11-24T10:00:00Z","type":"turn_context","payload":{"model":"gpt-6.2-sol"}}"#,
            r#"{"timestamp":"2026-11-24T10:00:01Z","type":"response_item","payload":{"type":"custom_tool_call","call_id":"c1","name":"exec"}}"#,
            r#"{"timestamp":"2026-11-24T10:00:01Z","type":"response_item","payload":{"type":"custom_tool_call","call_id":"c2","name":"apply_patch"}}"#,
            r#"{"timestamp":"2026-11-24T10:00:01Z","type":"response_item","payload":{"type":"function_call","call_id":"c3","name":"spawn_agent"}}"#,
            r#"{"timestamp":"2026-11-24T10:00:02Z","type":"event_msg","payload":{"type":"exec_command_end","exit_code":1}}"#,
            r#"{"timestamp":"2026-11-24T10:00:03Z","type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"input_tokens":1000,"cached_input_tokens":800,"output_tokens":50}},"rate_limits":{"primary":{"used_percent":12.0,"window_minutes":300,"resets_at":1795504593},"plan_type":"plus"}}}"#,
            r#"{"timestamp":"2026-11-24T10:00:04Z","type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"input_tokens":1000,"cached_input_tokens":800,"output_tokens":50}},"rate_limits":null}}"#,
        ]
        .join("\n");
        let mut state = ParseState::default();
        let parsed = parse_lines(AgentKind::Codex, &text, &mut state);
        let sum = total(&parsed);
        assert_eq!(sum.tokens, TokenUsage { input: 1000, output: 50, cached: 800, cache_write: 0 });
        assert_eq!((sum.messages, sum.tool_calls, sum.tool_errors), (1, 3, 1));
        // Mesmos nomes das tarefas (`codex exec`): `exec` vira `shell` e `apply_patch` vira `file_change`.
        let bucket = &parsed.buckets[&("2026-11-24T10".to_owned(), "gpt-6.2-sol".to_owned())];
        let names = [("shell", 1), ("file_change", 1), ("spawn_agent", 1)].map(|(n, c)| (n.to_owned(), c));
        assert_eq!(bucket.tools, HashMap::from(names));
        assert_eq!(state.plan.as_deref(), Some("plus"));
        assert_eq!(parsed.limits.unwrap().limits[0].used_percent, Some(12.0));

        let more = r#"{"timestamp":"2026-11-24T12:00:00Z","type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"input_tokens":1500,"cached_input_tokens":1000,"output_tokens":80}}}}"#;
        let next = total(&parse_lines(AgentKind::Codex, more, &mut state));
        assert_eq!(next.tokens, TokenUsage { input: 500, output: 30, cached: 200, cache_write: 0 });
    }

    #[test]
    fn omp_usa_o_custo_gravado_pela_cli() {
        let text = [
            r#"{"type":"message","timestamp":"2026-11-24T10:00:00Z","message":{"role":"assistant","model":"claude-opus-5-5","content":[{"type":"toolCall","id":"a","name":"read"}],"usage":{"input":2,"output":145,"cacheRead":18787,"cacheWrite":16958,"cost":{"total":0.1423294}}}}"#,
            r#"{"type":"message","timestamp":"2026-11-24T10:00:01Z","message":{"role":"toolResult","isError":true}}"#,
        ]
        .join("\n");
        let parsed = parse_lines(AgentKind::Omp, &text, &mut ParseState::default());
        let bucket = &parsed.buckets[&("2026-11-24T10".to_owned(), "claude-opus-5-5".to_owned())];
        assert!(bucket.has_cost);
        assert!((bucket.cost - 0.1423294).abs() < 1e-12);
        assert_eq!(bucket.tokens, TokenUsage { input: 35747, output: 145, cached: 18787, cache_write: 16958 });
        assert_eq!((bucket.tool_calls, bucket.tool_errors), (1, 1));
        assert_eq!(bucket.tools, HashMap::from([("read".to_owned(), 1)]));
    }

    #[test]
    fn antigravity_soma_tokens_ferramentas_e_erros_do_transcript() {
        let text = include_str!("adapters/fixtures/agy_transcript.jsonl");
        let parsed = parse_lines(AgentKind::Agy, text, &mut ParseState::default());
        assert!(parsed.tally.unknown.is_empty(), "{:?}", parsed.tally.unknown);
        let bucket = &parsed.buckets[&("2026-12-12T16".to_owned(), "gemini-4-neon-high".to_owned())];
        assert_eq!(bucket.tokens, TokenUsage { input: 23_671 + 50_061, output: 952, cached: 50_061, cache_write: 0 });
        assert_eq!((bucket.tool_calls, bucket.tool_errors), (4, 2));
        assert_eq!(bucket.tools.get("run_command"), Some(&2));
    }

    /// Pasta `~/.claude` falsa com o projeto `/av-comms/proj`: a sessão A cria um subagente e manda
    /// uma mensagem para a sessão B, que a recebe no meio do turno e lê.
    fn claude_home() -> (std::path::PathBuf, crate::sessions::Homes) {
        let root = std::env::temp_dir().join(format!("av-comms-scan-{}", uuid::Uuid::new_v4()));
        let dir = root.join("claude/projects/-av-comms-proj");
        std::fs::create_dir_all(dir.join("aaaa/subagents")).unwrap();
        let row = |session: &str, rest: &str| format!(r#"{{"sessionId":"{session}","cwd":"/av-comms/proj",{rest}}}"#);
        let a = [
            row("aaaa", r#""type":"user","timestamp":"2026-11-25T01:00:00Z","message":{"role":"user","content":"coordene"}"#),
            row("aaaa", r#""type":"assistant","timestamp":"2026-11-25T01:00:01Z","message":{"id":"m1","model":"claude-opus-5-5","content":[{"type":"tool_use","id":"toolu_spawn","name":"Agent","input":{"description":"Ler docs","subagent_type":"web-fetch","prompt":"Leia a página."}}],"usage":{"input_tokens":10,"output_tokens":5}}"#),
            row("aaaa", r#""type":"assistant","timestamp":"2026-11-25T01:00:02Z","message":{"id":"m2","model":"claude-opus-5-5","content":[{"type":"tool_use","id":"toolu_send","name":"SendMessage","input":{"to":"sessao-b","message":"Pode revisar?"}}],"usage":{"input_tokens":10,"output_tokens":5}}"#),
            row("aaaa", r#""type":"user","timestamp":"2026-11-25T01:00:03Z","message":{"role":"user","content":[{"tool_use_id":"toolu_send","type":"tool_result","content":[{"type":"text","text":"{\"success\":true,\"msg_id\":\"msg-1\"}"}]}]},"toolUseResult":{"success":true,"msg_id":"msg-1"}"#),
        ];
        std::fs::write(dir.join("aaaa.jsonl"), a.join("\n") + "\n").unwrap();
        let child = [
            r#"{"sessionId":"aaaa","agentId":"a1b2","isSidechain":true,"type":"user","timestamp":"2026-11-25T01:00:01Z","message":{"role":"user","content":"Leia a página."}}"#,
            r#"{"sessionId":"aaaa","agentId":"a1b2","isSidechain":true,"type":"assistant","timestamp":"2026-11-25T01:00:05Z","message":{"id":"s1","model":"claude-haiku-5-5","content":[],"usage":{"input_tokens":100,"output_tokens":50}}}"#,
        ];
        std::fs::write(dir.join("aaaa/subagents/agent-a1b2.jsonl"), child.join("\n") + "\n").unwrap();
        std::fs::write(
            dir.join("aaaa/subagents/agent-a1b2.meta.json"),
            r#"{"agentType":"web-fetch","description":"Ler docs","toolUseId":"toolu_spawn","spawnDepth":1,"finished":true}"#,
        )
        .unwrap();
        let envelope = r#"<cross-session-message from=\"uds:/x.sock\" from-name=\"sessao-a\" from-mode=\"prompting\">\nPode revisar?\n</cross-session-message>"#;
        let b = [
            row("bbbb", r#""type":"user","timestamp":"2026-11-25T00:59:00Z","message":{"role":"user","content":"revise"}"#),
            row("bbbb", &format!(r#""type":"queue-operation","operation":"enqueue","timestamp":"2026-11-25T01:00:02.500Z","content":"{envelope}""#)),
            row("bbbb", &format!(r#""type":"attachment","timestamp":"2026-11-25T01:00:02.600Z","attachment":{{"type":"queued_command","prompt":"{envelope}","delivery_id":"d-1","origin":{{"kind":"peer","msg_id":"msg-1","name":"sessao-a","body":"Pode revisar?"}}}}"#)),
            row("bbbb", r#""type":"queue-operation","operation":"remove","timestamp":"2026-11-25T01:00:04Z","reason":"absorbed_mid_turn","deliveryId":"d-1""#),
        ];
        std::fs::write(dir.join("bbbb.jsonl"), b.join("\n") + "\n").unwrap();
        let homes = crate::sessions::Homes { claude: vec![root.join("claude")], codex: root.join("codex"), omp: root.join("omp"), agy: root.join("agy") };
        (root, homes)
    }

    #[test]
    fn scan_soma_o_uso_dos_agents_de_um_workflow_do_claude() {
        let (root, homes) = claude_home();
        let run = root.join("claude/projects/-av-comms-proj/aaaa/subagents/workflows/wf_0a1b2c3d");
        std::fs::create_dir_all(&run).unwrap();
        let line = r#"{"sessionId":"aaaa","agentId":"c3d4","isSidechain":true,"type":"assistant","timestamp":"2026-11-25T01:00:07Z","message":{"id":"w1","model":"claude-haiku-5-5","content":[],"usage":{"input_tokens":1000,"output_tokens":1}}}"#;
        std::fs::write(run.join("agent-c3d4.jsonl"), format!("{line}\n")).unwrap();
        let store = crate::Store::in_memory().unwrap();
        scan(&store, &homes, vec!["/av-comms/proj".to_owned()], &Default::default()).unwrap();
        let stats = store.session_stat_rows(Some((AgentKind::ClaudeCode, "aaaa"))).unwrap();
        let tokens: u64 = stats.iter().map(|r| r.tokens.input).sum();
        assert_eq!(tokens, 1120);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn scan_liga_subagente_e_mensagem_entre_sessoes_do_claude() {
        use crate::comms::{Confidence, MessageStatus, NodeRef};
        let (root, homes) = claude_home();
        let store = crate::Store::in_memory().unwrap();
        let projects = vec!["/av-comms/proj".to_owned()];
        let (report, _, _) = scan(&store, &homes, projects.clone(), &Default::default()).unwrap();
        // Duas sessões e o subagente, que a lista de sessões não mostra.
        assert_eq!(report.files, 3);

        let a = crate::comms::session_view(&store, AgentKind::ClaudeCode, "aaaa").unwrap();
        let [child] = &a.children[..] else { panic!("{:?}", a.children) };
        assert_eq!(child.child, Some(NodeRef::Session { agent: AgentKind::ClaudeCode, id: "a1b2".into() }));
        assert_eq!((child.confidence, child.label.as_deref(), child.prompt.as_deref()), (Confidence::Exact, Some("Ler docs"), Some("Leia a página.")));
        let [sent] = &a.messages[..] else { panic!("{:?}", a.messages) };
        assert_eq!(sent.to, Some(NodeRef::Session { agent: AgentKind::ClaudeCode, id: "bbbb".into() }));
        assert_eq!((sent.status, sent.confidence), (MessageStatus::Read, Confidence::Exact));
        assert_eq!(sent.sent_at.unwrap().to_rfc3339(), "2026-11-25T01:00:02+00:00");
        assert_eq!(sent.delivered_at.unwrap().to_rfc3339(), "2026-11-25T01:00:02.500+00:00");
        assert_eq!(sent.read_at.unwrap().to_rfc3339(), "2026-11-25T01:00:04+00:00");

        let b = crate::comms::session_view(&store, AgentKind::ClaudeCode, "bbbb").unwrap();
        let [got] = &b.messages[..] else { panic!("{:?}", b.messages) };
        assert_eq!((got.id.as_str(), got.from.clone(), got.status), ("msg-1", Some(NodeRef::Session { agent: AgentKind::ClaudeCode, id: "aaaa".into() }), MessageStatus::Read));

        let sub = crate::comms::session_view(&store, AgentKind::ClaudeCode, "a1b2").unwrap();
        assert_eq!(sub.parents[0].parent, NodeRef::Session { agent: AgentKind::ClaudeCode, id: "aaaa".into() });
        let tree = crate::comms::session_tree(&store, AgentKind::ClaudeCode, "a1b2").unwrap();
        assert_eq!(tree.root, NodeRef::Session { agent: AgentKind::ClaudeCode, id: "aaaa".into() });
        assert_eq!(tree.nodes.len(), 2);

        // O uso do subagente soma na sessão que o criou, e ele não conta como outra sessão.
        let stats = store.session_stat_rows(Some((AgentKind::ClaudeCode, "aaaa"))).unwrap();
        let tokens: u64 = stats.iter().map(|r| r.tokens.input).sum();
        assert_eq!(tokens, 120);
        assert!(stats.iter().any(|r| r.model == "claude-haiku-5-5"));
        let usage = store.durable_usage(&crate::store::HistoryFilter { source: crate::store::HistorySource::Sessions, from: Some("2026-11-24T00:00:00Z".parse().unwrap()), ..Default::default() }).unwrap();
        let sessions: u64 = usage.iter().map(|r| r.tasks).sum();
        assert_eq!(sessions, 2, "aaaa conta uma vez em cada modelo e bbbb não tem uso: {usage:?}");
        let active = store.recent_session_files(0).unwrap();
        assert!(active.iter().all(|s| s.id != "a1b2"));
        // O subagente vem dentro da sessão que o criou, com o modelo e o título dele.
        let pai = active.iter().find(|s| s.id == "aaaa").unwrap();
        let [filha] = &pai.children[..] else { panic!("{:?}", pai.children) };
        assert_eq!((filha.id.as_str(), filha.model.as_deref()), ("a1b2", Some("claude-haiku-5-5")));
        assert!(filha.path.as_deref().is_some_and(|p| p.ends_with(".jsonl")));
        assert!(pai.last_event_at >= filha.last_event_at);
        assert!(active.iter().find(|s| s.id == "bbbb").unwrap().children.is_empty());
        // Uma filha mexida na janela mantém a mãe na lista, mesmo com o arquivo da mãe parado.
        store.set_session_mtime("aaaa", 100);
        store.set_session_mtime("a1b2", 5000);
        let recentes = store.recent_session_files(4000).unwrap();
        let pai = recentes.iter().find(|s| s.id == "aaaa").expect("a mãe segue na lista pela filha");
        assert_eq!((pai.children.len(), pai.last_event_at.timestamp()), (1, 5000));
        assert!(store.recent_session_files(6000).unwrap().iter().all(|s| s.id != "aaaa"));
        // Modelo e começo vêm do índice (o primeiro balde de uso: a primeira resposta); o modelo é o
        // último da própria sessão, não o do subagente.
        let a = active.iter().find(|s| s.id == "aaaa").unwrap();
        assert_eq!(a.model.as_deref(), Some("claude-opus-5-5"));
        assert_eq!(a.started_at.unwrap().to_rfc3339(), "2026-11-25T01:00:01+00:00");
        assert!(a.path.as_deref().is_some_and(|p| p.ends_with("aaaa.jsonl")));
        let b = active.iter().find(|s| s.id == "bbbb").unwrap();
        assert_eq!((b.model.as_deref(), b.started_at), (None, None), "bbbb não tem uso indexado");

        // Uma segunda passada sem mudanças não repete nada.
        scan(&store, &homes, projects, &Default::default()).unwrap();
        assert_eq!(crate::comms::session_view(&store, AgentKind::ClaudeCode, "aaaa").unwrap().messages.len(), 1);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn passada_avisa_so_as_sessoes_que_mudaram_e_o_laco_quente_ve_a_mudanca() {
        use crate::model::SessionRef;
        let (root, homes) = claude_home();
        let store = crate::Store::in_memory().unwrap();
        let projects = vec!["/av-comms/proj".to_owned()];
        let tasks = std::collections::HashSet::new();
        let sref = |id: &str, root: Option<&str>| SessionRef { agent: AgentKind::ClaudeCode, id: id.into(), root: root.map(Into::into) };
        let (report, _, _) = scan(&store, &homes, projects.clone(), &tasks).unwrap();
        let mut changed = report.changed.clone();
        changed.sort_by(|a, b| a.id.cmp(&b.id));
        assert_eq!(changed, [sref("a1b2", Some("aaaa")), sref("aaaa", None), sref("bbbb", None)]);
        // Sem mudança: a passada completa e o laço quente não avisam nada (nem leem a lista de tarefas).
        assert!(scan(&store, &homes, projects.clone(), &tasks).unwrap().0.changed.is_empty());
        let (hot, _, _) = scan_hot(&store, &projects, 0, || panic!("nada mudou")).unwrap();
        assert_eq!((hot.updated, hot.changed.len()), (0, 0));

        // O subagente ganha uma resposta: o laço quente relê só ele e avisa com a raiz.
        let child = root.join("claude/projects/-av-comms-proj/aaaa/subagents/agent-a1b2.jsonl");
        let mut file = std::fs::OpenOptions::new().append(true).open(&child).unwrap();
        std::io::Write::write_all(&mut file, br#"{"sessionId":"aaaa","agentId":"a1b2","isSidechain":true,"type":"assistant","timestamp":"2026-11-25T01:00:09Z","message":{"id":"s2","model":"claude-haiku-5-5","content":[],"usage":{"input_tokens":7,"output_tokens":1}}}"#).unwrap();
        std::io::Write::write_all(&mut file, b"\n").unwrap();
        drop(file);
        let (hot, _, _) = scan_hot(&store, &projects, 0, || Ok(tasks.clone())).unwrap();
        assert_eq!(hot.changed, [sref("a1b2", Some("aaaa"))]);
        let tokens: u64 = store.session_stat_rows(Some((AgentKind::ClaudeCode, "aaaa"))).unwrap().iter().map(|r| r.tokens.input).sum();
        assert_eq!(tokens, 127, "a linha nova soma no pai");
        // A passada completa não relê o que o laço quente já leu.
        assert!(scan(&store, &homes, projects.clone(), &tasks).unwrap().0.changed.is_empty());
        // Fora da janela (arquivos mexidos antes de `since`) ou de um projeto, o laço quente nem olha.
        assert_eq!(store.hot_session_files(i64::MAX).unwrap(), []);
        // A sessão principal ganha só um pedaço de linha (a CLI ainda está escrevendo).
        let main = root.join("claude/projects/-av-comms-proj/aaaa.jsonl");
        // `write` e não `append`: no Windows, só acrescentar não deixa mudar o tamanho.
        std::fs::OpenOptions::new().write(true).open(&main).unwrap().set_len(std::fs::metadata(&main).unwrap().len() + 1).unwrap();
        let (hot, _, _) = scan_hot(&store, &["/outro".to_owned()], 0, || panic!("fora dos projetos")).unwrap();
        assert!(hot.changed.is_empty());
        let (hot, _, _) = scan_hot(&store, &projects, 0, || Ok(tasks.clone())).unwrap();
        assert_eq!((hot.updated, hot.changed.len()), (1, 0), "um pedaço de linha não vira aviso");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn codex_atual_conta_a_falha_do_item_e_o_shell_command_como_shell() {
        let text = [
            r#"{"timestamp":"2026-12-24T10:00:00Z","type":"turn_context","payload":{"model":"gpt-6.2-sol"}}"#,
            r#"{"timestamp":"2026-12-24T10:00:01Z","type":"response_item","payload":{"type":"function_call","call_id":"c1","name":"shell_command"}}"#,
            r#"{"timestamp":"2026-12-24T10:00:02Z","type":"event_msg","payload":{"type":"item_completed","item":{"type":"CommandExecution","status":"failed","exit_code":1}}}"#,
            r#"{"timestamp":"2026-12-24T10:00:03Z","type":"event_msg","payload":{"type":"item_completed","item":{"type":"CommandExecution","status":"completed","exit_code":0}}}"#,
            r#"{"timestamp":"2026-12-24T10:00:04Z","type":"event_msg","payload":{"type":"item_completed","item":{"type":"AgentMessage"}}}"#,
        ].join("\n");
        let parsed = parse_lines(AgentKind::Codex, &text, &mut ParseState::default());
        let sum = total(&parsed);
        assert_eq!((sum.tool_calls, sum.tool_errors), (1, 1));
        assert!(parsed.buckets.values().any(|b| b.tools.contains_key("shell")));
        assert!(unknown(&parsed).is_empty());
    }

    #[test]
    fn um_arquivo_ilegivel_nao_para_a_passada_e_a_linha_pela_metade_nao_reabre_o_arquivo() {
        let dir = tempfile::tempdir().unwrap();
        let store = crate::Store::in_memory().unwrap();
        let session = |id: &str| crate::sessions::IndexableSession {
            agent: AgentKind::ClaudeCode, id: id.into(), path: dir.path().join(id), cwd: Some("/proj".into()), title: None, parent: None,
        };
        // Uma pasta no lugar do arquivo: existe, mas a leitura falha, como a de um arquivo sem permissão.
        std::fs::create_dir(dir.path().join("ruim")).unwrap();
        let line = r#"{"type":"assistant","timestamp":"2026-11-24T10:00:00Z","message":{"id":"m1","model":"claude-opus-5-5","content":[],"usage":{"input_tokens":2,"output_tokens":1}}}"#;
        std::fs::write(dir.path().join("boa"), format!("{line}\n")).unwrap();
        let pricing = store.history_session_pricing().unwrap();
        let pass = || index(&store, [(session("ruim"), None), (session("boa"), None)], &Default::default(), &pricing).unwrap().0;
        assert_eq!(pass().changed.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), ["boa"]);

        // A CLI ainda escreve a linha seguinte: o tamanho visto fica gravado, e a posição continua no fim da última inteira.
        std::fs::write(dir.path().join("boa"), format!("{line}\n{{\"type\"")).unwrap();
        pass();
        let saved = store.session_file(AgentKind::ClaudeCode, "boa").unwrap().unwrap();
        assert_eq!((saved.size, saved.offset), (line.len() as u64 + 8, line.len() as u64 + 1));
        assert_eq!(pass().updated, 0);
        std::fs::write(dir.path().join("boa"), format!("{line}\n{}\n", line.replace("m1", "m2"))).unwrap();
        pass();
        let rows = store.session_stat_rows(Some((AgentKind::ClaudeCode, "boa"))).unwrap();
        assert_eq!(rows.iter().map(|r| r.messages).sum::<u64>(), 2);
    }

    #[test]
    fn mensagem_entre_conversas_do_av_entra_no_indice_sem_o_uso_nem_os_subagentes() {
        use crate::comms::{MessageStatus, NodeRef};
        let (root, homes) = claude_home();
        let store = crate::Store::in_memory().unwrap();
        let tasks = std::collections::HashSet::from(["aaaa".to_owned(), "bbbb".to_owned()]);
        let (report, _, _) = scan(&store, &homes, vec!["/av-comms/proj".to_owned()], &tasks).unwrap();
        // A tela precisa saber que a mensagem chegou.
        let mut changed: Vec<_> = report.changed.iter().map(|s| s.id.as_str()).collect();
        changed.sort_unstable();
        assert_eq!(changed, ["aaaa", "bbbb"]);

        let mut a = crate::comms::session_view(&store, AgentKind::ClaudeCode, "aaaa").unwrap();
        assert!(a.children.is_empty(), "o subagente já vem do log da tarefa");
        let task = uuid::Uuid::new_v4();
        crate::comms::own_by_tasks(&mut a.messages, &HashMap::from([("bbbb".to_owned(), task.to_string())]));
        let [sent] = &a.messages[..] else { panic!("{:?}", a.messages) };
        assert_eq!((sent.from.clone(), sent.to.clone()), (Some(NodeRef::Session { agent: AgentKind::ClaudeCode, id: "aaaa".into() }), Some(NodeRef::Task { id: task })));
        assert_eq!((sent.status, sent.body.as_deref()), (MessageStatus::Read, Some("Pode revisar?")));
        let b = crate::comms::session_view(&store, AgentKind::ClaudeCode, "bbbb").unwrap();
        assert_eq!((b.messages.len(), b.messages[0].id.as_str()), (1, "msg-1"));

        // O laço curto vigia as duas, e a leitura seguinte não apaga nem repete o que já entrou.
        let hot: Vec<_> = store.hot_session_files(0).unwrap().into_iter().map(|f| f.id).collect();
        assert!(hot.contains(&"aaaa".to_owned()) && hot.contains(&"bbbb".to_owned()) && !hot.contains(&"a1b2".to_owned()), "{hot:?}");
        let path = root.join("claude/projects/-av-comms-proj/aaaa.jsonl");
        let more = r#"{"sessionId":"aaaa","cwd":"/av-comms/proj","type":"user","timestamp":"2026-11-25T01:05:00Z","message":{"role":"user","content":"siga"}}"#;
        std::fs::write(&path, std::fs::read_to_string(&path).unwrap() + more + "\n").unwrap();
        let (report, _, _) = scan_hot(&store, &["/av-comms/proj".to_owned()], 0, || Ok(tasks.clone())).unwrap();
        assert!(report.changed.is_empty(), "sem mensagem nova não há aviso: {:?}", report.changed);
        assert_eq!(crate::comms::session_view(&store, AgentKind::ClaudeCode, "aaaa").unwrap().messages.len(), 1);
        assert!(store.session_stat_rows(Some((AgentKind::ClaudeCode, "aaaa"))).unwrap().is_empty());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn subagente_de_tarefa_do_av_fica_de_fora_como_a_tarefa() {
        let (root, homes) = claude_home();
        let store = crate::Store::in_memory().unwrap();
        let tasks = std::collections::HashSet::from(["aaaa".to_owned()]);
        scan(&store, &homes, vec!["/av-comms/proj".to_owned()], &tasks).unwrap();
        assert!(store.session_file(AgentKind::ClaudeCode, "a1b2").unwrap().unwrap().skipped);
        assert!(store.session_stat_rows(Some((AgentKind::ClaudeCode, "aaaa"))).unwrap().is_empty());
        std::fs::remove_dir_all(root).unwrap();
    }

    fn unknown(parsed: &Parsed) -> Vec<(&str, u64)> {
        let mut list: Vec<_> = parsed.tally.unknown.iter().map(|(n, c)| (n.as_str(), *c)).collect();
        list.sort();
        list
    }

    #[test]
    fn claude_separa_ruido_conhecido_de_formato_novo() {
        // Linhas reais do log do Claude Code (encurtadas); a última é um tipo inventado.
        let text = [
            r#"{"type":"ai-title","aiTitle":"Aviso de formato desconhecido","sessionId":"ce8476a7-e56e-4924-af90-a52c0ffebf71"}"#,
            r#"{"type":"last-prompt","lastPrompt":"Contexto","leafUuid":"3c9f38e0-f75a-478d-a9db-f46a3f992e7c","sessionId":"ce8476a7"}"#,
            r#"{"type":"cost-state","sessionId":"4332fec9","totalCostUSD":0.2282033,"modelUsage":{"claude-haiku-5-5":{"inputTokens":1183,"outputTokens":346,"costUSD":0.0002913}}}"#,
            r#"{"type":"assistant","timestamp":"2026-11-24T10:00:00Z","message":{"id":"m1","model":"claude-opus-5-5","content":[],"usage":{"input_tokens":2,"output_tokens":10}}}"#,
            r#"{"type":"usage-v2","timestamp":"2026-11-24T10:00:01Z","usage":{"input_tokens":2}}"#,
            r#"{"sem":"tipo"}"#,
            "não é json",
        ]
        .join("\n");
        let parsed = parse_lines(AgentKind::ClaudeCode, &text, &mut ParseState::default());
        assert_eq!(parsed.tally.lines, 6);
        assert_eq!(unknown(&parsed), [(crate::formats::NO_TYPE, 1), ("usage-v2", 1)]);
    }

    /// Tipos do Claude Code 2.1.335 a 2.1.358, com as chaves reais e valores inventados.
    #[test]
    fn claude_nao_estranha_o_que_nao_traz_uso_nem_conta_a_chamada_duas_vezes() {
        let text = [
            r#"{"type":"api-request-route","provider":"firstParty","credential":"oauth","sessionId":"s1"}"#,
            r#"{"type":"curious-sprout","sessionId":"s1","began":"2026-12-24T10:00:00Z","account":"a","organization":"o"}"#,
            r#"{"type":"bridge-session","sessionId":"s1","bridgeSessionId":"b","lastSequenceNum":3}"#,
            r#"{"type":"denial-counts","sessionId":"s1","consecutive":0,"total":1}"#,
            r#"{"type":"call-started","sessionId":"s1","timestamp":"2026-12-24T10:00:00Z","toolUseId":"t1","name":"Bash","input":{"command":"ls"}}"#,
            r#"{"type":"host-row","sessionId":"s1","timestamp":"2026-12-24T10:00:00Z","ranByToolUseId":"t0","block":{"type":"tool_use","id":"t1","name":"Bash","input":{"command":"ls"}}}"#,
            r#"{"type":"assistant","timestamp":"2026-12-24T10:00:00Z","message":{"id":"m1","model":"claude-opus-5-5","content":[{"type":"tool_use","id":"t1","name":"Bash","input":{"command":"ls"}}],"usage":{"input_tokens":2,"output_tokens":10}}}"#,
        ]
        .join("\n");
        let parsed = parse_lines(AgentKind::ClaudeCode, &text, &mut ParseState::default());
        assert_eq!(parsed.tally.lines, 7);
        assert_eq!(unknown(&parsed), []);
        assert_eq!(total(&parsed).tool_calls, 1);
    }

    #[test]
    fn codex_conta_subtipos_desconhecidos_pelo_nome_composto() {
        let text = [
            r#"{"timestamp":"2026-11-24T05:48:22.112Z","ordinal":8,"type":"world_state","payload":{"full":true,"state":{}}}"#,
            r#"{"timestamp":"2026-11-24T05:48:22.175Z","ordinal":13,"type":"event_msg","payload":{"type":"item_completed","thread_id":"01a20c19","item":{"type":"UserMessage","id":"01a20c19-1d1f"}}}"#,
            r#"{"timestamp":"2026-11-24T05:48:25.444Z","ordinal":17,"type":"token_usage_record","payload":{"thread_id":"01a20c19","usage":{"input_tokens":30744,"cached_input_tokens":14976,"output_tokens":88}}}"#,
            r#"{"timestamp":"2026-11-24T05:48:25.626Z","ordinal":20,"type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"input_tokens":30744,"cached_input_tokens":14976,"output_tokens":88}}}}"#,
            r#"{"timestamp":"2026-11-24T05:48:26Z","type":"event_msg","payload":{"type":"exec_command_end","exit_code":0}}"#,
            r#"{"timestamp":"2026-11-24T05:48:27Z","type":"event_msg","payload":{"type":"token_delta","usage":{"input_tokens":5}}}"#,
            r#"{"timestamp":"2026-11-24T05:48:28Z","type":"response_item","payload":{"type":"tool_search_call"}}"#,
        ]
        .join("\n");
        let parsed = parse_lines(AgentKind::Codex, &text, &mut ParseState::default());
        assert_eq!(parsed.tally.lines, 7);
        assert_eq!(unknown(&parsed), [("event_msg/token_delta", 1), ("response_item/tool_search_call", 1)]);
        // O `token_usage_record` não soma de novo o que o `token_count` já trouxe.
        assert_eq!(total(&parsed).tokens.input, 30744);
    }

    #[test]
    fn omp_aponta_o_model_usage_que_a_leitura_nao_soma() {
        // `model_usage` é o uso das chamadas auxiliares do Oh My Pi (título, previsão do editor). A
        // leitura não soma esse uso; até isso mudar, ele aparece como desconhecido.
        let text = [
            r#"{"type":"title","v":1,"title":"OPEN: Entender para que serve OpenAdapt","source":"auto","updatedAt":"2026-11-21T20:51:42.034Z"}"#,
            r#"{"type":"model_change","id":"e1affb3d","parentId":null,"timestamp":"2026-11-21T20:51:32.353Z","model":"openai-codex/gpt-6.2-sol"}"#,
            r#"{"type":"model_usage","id":"1048951f","parentId":"c6f37a53","timestamp":"2026-11-21T20:51:42.026Z","purpose":"title-fork","provider":"openai-codex","model":"gpt-6.2-sol","usage":{"input":716,"output":31,"cacheRead":17920,"cacheWrite":0,"cost":{"total":0.003534}}}"#,
            r#"{"type":"message","timestamp":"2026-11-21T20:51:43Z","message":{"role":"user","content":[]}}"#,
            r#"{"type":"message","timestamp":"2026-11-21T20:51:44Z","message":{"role":"toolResult","isError":false}}"#,
            r#"{"type":"message","timestamp":"2026-11-21T20:51:45Z","message":{"role":"critic","content":[]}}"#,
        ]
        .join("\n");
        let parsed = parse_lines(AgentKind::Omp, &text, &mut ParseState::default());
        assert_eq!(parsed.tally.lines, 6);
        assert_eq!(unknown(&parsed), [("message/critic", 1), ("model_usage", 1)]);
    }
}

#[cfg(test)]
mod historico_uso {
    use super::*;

    #[test]
    fn preserva_o_prefixo_quando_o_cache_e_o_log_sao_reconstruidos() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path().join("claude");
        let dir = home.join("projects/-av-hist-proj");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("sessao.jsonl");
        let line = |message: &str, at: &str, input: u64| {
            serde_json::json!({"sessionId":"sessao","cwd":"/av-hist/proj","type":"assistant",
                "timestamp":at,"message":{"id":message,"model":"claude-opus-5-5","usage":{"input_tokens":input,"output_tokens":1}}}).to_string() + "\n"
        };
        let original = line("a", "2025-02-03T12:11:00Z", 10) + &line("b", "2025-02-04T12:11:00Z", 20);
        std::fs::write(&path, &original).unwrap();
        let homes = crate::sessions::Homes { claude: vec![home], codex: tmp.path().join("codex"), omp: tmp.path().join("omp"), agy: tmp.path().join("agy") };
        let projects = vec!["/av-hist/proj".to_owned()];
        let db = tmp.path().join("av.db");
        let store = crate::Store::open(&db).unwrap();
        let scan_all = |store: &crate::Store| scan(store, &homes, projects.clone(), &Default::default()).unwrap();
        let tokens = |store: &crate::Store| store.usage_history(&Default::default()).unwrap().observations
            .into_iter().map(|o| o.tokens.unwrap().input).sum::<u64>();
        scan_all(&store);
        let totals = |store: &crate::Store| store.durable_session_totals(Some((AgentKind::ClaudeCode, "sessao"))).unwrap();
        let before = totals(&store).remove(0);
        assert_eq!(before.tokens.input, 30);
        let old_price = before.spent.expect("tarifa inicial");
        assert_eq!(tokens(&store), 30);
        std::fs::write(&path, &original[..original.find('\n').unwrap() + 1]).unwrap();
        scan_all(&store);
        assert_eq!(tokens(&store), 30, "o prefixo lido não apaga o segundo dia");
        drop(store);
        let conn = rusqlite::Connection::open(&db).unwrap();
        conn.execute("DELETE FROM settings WHERE key = 'comms_index_version'", []).unwrap();
        conn.execute("INSERT INTO settings VALUES ('model_prices',?1)",
            [r#"{"claude-opus-5-5":{"input":1000000.0,"output":0.0}}"#]).unwrap();
        drop(conn);
        let store = crate::Store::open(&db).unwrap();
        let after = totals(&store).remove(0);
        assert_eq!(after.tokens.input, 30);
        assert_eq!(after.spent, Some(old_price), "reset e tarifa nova não recalculam o passado");
        std::fs::write(&path, original.clone() + &line("c", "2025-02-04T12:30:00Z", 5)).unwrap();
        scan_all(&store);
        scan_all(&store);
        assert_eq!(tokens(&store), 35, "só o trecho novo aumenta o balde");
        let appended = totals(&store).remove(0);
        assert_eq!(appended.tokens.input, 35);
        assert_eq!(appended.spent, Some(old_price + 5.0));
        // Log reescrito com outro conteúdo: o que já estava gravado fica, e o uso novo continua entrando.
        std::fs::write(&path, original[..original.find('\n').unwrap() + 1].to_owned() + &line("e", "2025-02-05T09:00:00Z", 7)).unwrap();
        scan_all(&store);
        scan_all(&store);
        assert_eq!(tokens(&store), 42, "a reescrita não para o histórico nem soma de novo o trecho antigo");
    }
}
