//! Limites de uso dos planos por assinatura e preços dos modelos.
//!
//! - **Claude, no stream:** `EventKind::RateLimit` (do `rate_limit_event`) não vai para o log;
//!   `Runner::emit` entrega a `record_limits`, que guarda o último estado por agent e conta (chave
//!   `usage_limits` em `settings`; as tarefas usam a conta principal, que `usage_limits()` põe primeiro) e
//!   publica `BusMessage::LimitsUpdated`.
//! - **Claude, pelo statusline:** [`crate::statusline`] lê o que o statusline grava em
//!   `<AV_LIMITS_DIR>/claude_code/<conta>.json`, a cada passada do indexador (`statusline_limits`).
//!   `statusline::install`/`remove` (botão na aba Contas) trocam só o `statusLine` do `settings.json` da
//!   conta, guardando o anterior em `<AV_LIMITS_DIR>/statusline-backup/`: é a única escrita nas pastas do
//!   Claude, e só a pedido do usuário.
//! - **Codex:** não manda no stream; no fim do turno, `sessions::codex_limits` lê o fim da sessão da
//!   tarefa.
//! - **Antigravity (e qualquer CLI com [`Adapter::usage_limits_args`]):** não manda no stream nem no
//!   transcript; [`Manager::refresh_cli_limits`] consulta o comando da CLI (`agy usage --json`) no fim
//!   dos turnos e periodicamente pelo daemon.
//! - **Preço** (`model_price`): chave `model_prices` em `settings`, depois o catálogo do Oh My Pi
//!   (`catalog::codex_price_in` / `claude_price_in`), a tabela embutida (`catalog::OPENAI_PRICES` /
//!   `ANTHROPIC_PRICES`, atualize junto com as páginas de preços) e por fim o cache local de benchmarks
//!   do provedor de modelos (`benchmarks::CACHE_KEY`, opcional). A embutida vale antes porque traz o
//!   preço da escrita em cache, que o serviço quase nunca informa.

use std::collections::HashMap;

use chrono::Utc;

use crate::model::{AgentKind, BusMessage};

use super::{Manager, USAGE_LIMITS_KEY};

/// Chave em `settings` dos preços definidos pelo usuário, por modelo (`ModelPrice`).
const MODEL_PRICES_KEY: &str = "model_prices";

impl Manager {
    /// Junta às leituras das sessões as do statusline ([`crate::statusline`]), ficando com a mais nova
    /// de cada conta. Faz I/O de disco: chame fora do runtime.
    pub(super) fn statusline_limits(&self, readings: &mut HashMap<crate::session_stats::LimitKey, crate::session_stats::LimitReading>) {
        let Some(dir) = self.inner.limits_dir.get() else { return };
        for (key, reading) in crate::statusline::read(dir) {
            match readings.get_mut(&key) {
                // A sessão só grava a janela que bloqueou; o statusline traz todas.
                Some(old) if old.at > reading.at => {}
                _ => {
                    readings.insert(key, reading);
                }
            }
        }
    }

    /// Limites lidos numa sessão: só valem se forem mais novos que os guardados, e trocam só as
    /// janelas que trazem (o Claude grava na sessão só a janela que bloqueou).
    pub(super) fn merge_limits(&self, agent: AgentKind, account: Option<String>, reading: crate::session_stats::LimitReading) {
        let merged = {
            let map = self.inner.usage_limits.lock().unwrap();
            let old = map.get(&(agent, account.clone()));
            if old.is_some_and(|old| old.updated_at >= reading.at) {
                return;
            }
            // Cada janela fica no lugar dela: com a ordem trocada, a mesma leitura pareceria outra (`store_limits`).
            let mut limits = old.map(|o| o.limits.clone()).unwrap_or_default();
            for new in reading.limits {
                match limits.iter_mut().find(|l| l.window == new.window) {
                    Some(old) => *old = new,
                    None => limits.push(new),
                }
            }
            crate::model::AgentLimits { agent, account, limits, plan: reading.plan.or_else(|| old.and_then(|o| o.plan.clone())), updated_at: reading.at }
        };
        self.store_limits(merged);
    }

    /// Últimos limites de uso informados por cada agent e conta. Em cada agent, a conta que o daemon
    /// usa vem primeiro (é a das tarefas, a que o aviso do Delegar olha) e as outras pelo nome.
    pub fn usage_limits(&self) -> Vec<crate::model::AgentLimits> {
        let mut list: Vec<_> = self.inner.usage_limits.lock().unwrap().values().cloned().collect();
        let claude = self.default_account(AgentKind::ClaudeCode);
        list.sort_by(|a, b| {
            let other = |l: &crate::model::AgentLimits| l.agent == AgentKind::ClaudeCode && l.account.is_some() && l.account != claude;
            (a.agent.as_str(), other(a), &a.account).cmp(&(b.agent.as_str(), other(b), &b.account))
        });
        list
    }

    /// Guarda os limites que um agent acabou de informar e avisa os clientes.
    pub(super) fn record_limits(&self, agent: AgentKind, account: Option<String>, limits: Vec<crate::model::UsageLimit>, plan: Option<String>) {
        if limits.is_empty() {
            return;
        }
        let account = account.or_else(|| self.default_account(agent));
        // O Claude Code pode mandar só a janela que bloqueou; as outras CLIs mandam todas.
        if agent == AgentKind::ClaudeCode {
            return self.merge_limits(agent, account, crate::session_stats::LimitReading { at: Utc::now(), limits, plan });
        }
        self.store_limits(crate::model::AgentLimits { agent, account, limits, plan, updated_at: Utc::now() });
    }

    /// Consulta os limites do plano pela CLI de um agent que os expõe por comando
    /// ([`crate::adapters::Adapter::usage_limits_args`]), como `agy usage --json`.
    /// Devolve `true` quando leu e gravou limites válidos.
    pub async fn refresh_cli_limits(&self, kind: AgentKind) -> bool {
        let adapter = crate::adapters::of(kind);
        let Some(args) = adapter.usage_limits_args() else {
            return false;
        };
        let Some(program) = self.resolve_binary(kind) else {
            return false;
        };
        let Ok((success, output)) = super::login::run_status(&program, args, &[]).await else {
            return false;
        };
        let Some((limits, plan)) = adapter.parse_usage_limits(success, &output) else {
            return false;
        };
        let mgr = self.clone();
        let _ = tokio::task::spawn_blocking(move || mgr.record_limits(kind, None, limits, plan)).await;
        true
    }

    /// Atualiza os limites de todas as CLIs que informam cota por comando.
    pub async fn refresh_all_cli_limits(&self) {
        for kind in AgentKind::ALL {
            if crate::adapters::of(kind).usage_limits_args().is_some() {
                self.refresh_cli_limits(kind).await;
            }
        }
    }

    fn store_limits(&self, entry: crate::model::AgentLimits) {
        let key = (entry.agent, entry.account.clone());
        let all: Vec<_> = {
            let mut map = self.inner.usage_limits.lock().unwrap();
            if map.get(&key).is_some_and(|old| old.limits == entry.limits && old.plan == entry.plan) {
                // Igual ao último: só a hora muda; não vale uma gravação a cada turno.
                map.insert(key, entry);
                return;
            }
            map.insert(key, entry.clone());
            map.values().cloned().collect()
        };
        if let Err(e) = self.save_setting(USAGE_LIMITS_KEY, &all) {
            tracing::warn!("falha ao gravar os limites de uso: {e:#}");
        }
        self.publish(BusMessage::LimitsUpdated(entry));
    }

    /// Preço por milhão de tokens de um modelo: o que o usuário definiu (chave `model_prices` em
    /// `settings`), o catálogo do Oh My Pi, as tabelas embutidas da OpenAI e da Anthropic e, por fim, o
    /// cache local de benchmarks.
    pub async fn model_price(&self, agent: AgentKind, model: &str) -> Option<crate::model::ModelPrice> {
        let custom: HashMap<String, crate::model::ModelPrice> =
            crate::store::off_runtime(|| self.load_setting(MODEL_PRICES_KEY)).unwrap_or_default();
        if let Some(price) = custom.get(model) {
            return Some(*price);
        }
        let omp = self.models(AgentKind::Omp, None, false).await.ok();
        let benchmark_price = || -> Option<crate::model::ModelPrice> {
            let cache: Option<crate::benchmarks::BenchmarkCache> =
                crate::store::off_runtime(|| self.load_setting(crate::benchmarks::CACHE_KEY)).ok().flatten();
            crate::benchmarks::BenchmarkIndex::new(cache?.models).find(model, None).and_then(|b| b.price)
        };
        match agent {
            AgentKind::Codex => omp
                .and_then(|omp| crate::catalog::codex_price_in(&omp, model))
                .or_else(|| crate::catalog::builtin_openai_price(model))
                .or_else(benchmark_price),
            AgentKind::ClaudeCode => omp
                .and_then(|omp| crate::catalog::claude_price_in(&omp, model))
                .or_else(|| crate::catalog::builtin_anthropic_price(model))
                .or_else(benchmark_price),
            // O Antigravity não informa custo: estima pelo preço do Gemini.
            AgentKind::Agy => omp.and_then(|omp| crate::catalog::agy_price_in(&omp, model)).or_else(|| crate::catalog::agy_price_in(&[], model)).or_else(benchmark_price),
            // O Oh My Pi grava o custo; não precisa de preço.
            AgentKind::Omp => None,
        }
    }

    /// Onde a CLI grava a sessão da tarefa; `None` sem sessão.
    pub(super) fn session_probe(&self, task: &crate::Task) -> Option<crate::adapters::SessionProbe> {
        Some(crate::adapters::SessionProbe {
            session: task.session_id.clone()?, started: task.created_at, turn_started: task.started_at, codex_home: self.inner.codex_home.get().cloned(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{LimitStatus, UsageLimit};

    #[test]
    fn a_mesma_janela_lida_de_novo_nao_troca_a_ordem_nem_avisa() {
        let mgr = Manager::new(crate::Store::in_memory().unwrap()).unwrap();
        let limit = |window: &str| UsageLimit { window: window.into(), used_percent: Some(10.0), resets_at: None, status: LimitStatus::Allowed };
        mgr.record_limits(AgentKind::ClaudeCode, Some("claude".into()), vec![limit("five_hour"), limit("weekly")], None);
        let mut bus = mgr.subscribe();
        for _ in 0..2 {
            mgr.record_limits(AgentKind::ClaudeCode, Some("claude".into()), vec![limit("five_hour")], None);
        }
        let windows: Vec<_> = mgr.usage_limits()[0].limits.iter().map(|l| l.window.clone()).collect();
        assert_eq!(windows, ["five_hour", "weekly"]);
        assert!(bus.try_recv().is_err(), "nada mudou");
    }
}
