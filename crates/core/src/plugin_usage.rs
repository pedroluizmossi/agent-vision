//! O uso dos plugins, medido pelo daemon (ADR 0080): os tipos gravados e a regra que resume tudo num estado.
//!
//! - **Contagens por hora**, somadas por plugin, versão, nome, origem e resultado. Nunca uma linha por pedido.
//! - **Só o que não identifica o trabalho:** o nome é um método do protocolo ou um domínio, e a falha é uma
//!   [`UsageOutcome`]. Endereço, argumento, resposta e texto de erro não têm onde entrar.
//! - **O estado olha a última vez, não a soma** ([`summarize`]): uma falha de login de manhã não deixa o plugin em atenção
//!   depois que o mesmo domínio voltou a responder.

use std::collections::BTreeMap;

use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};

/// Chave da tabela `settings`: por quantos dias guardar. `0` desliga a medição.
pub const KEEP_DAYS_KEY: &str = "plugin_usage_days";
pub const DEFAULT_KEEP_DAYS: u32 = 30;
pub const MAX_KEEP_DAYS: u32 = 90;
/// O período do resumo de cada plugin.
pub const SUMMARY_HOURS: i64 = 24;
/// Quedas no período do resumo que já contam como instabilidade.
const UNSTABLE_CRASHES: u64 = 3;
/// Um limite que renova antes disto não é motivo de atenção: passa sozinho.
const LONG_WINDOW_MINUTES: i64 = 5;
/// Sem saber quando o limite renova (o daemon reiniciou), depois disto ele já renovou, mesmo sem ninguém ter pedido de novo.
const RENEWED_MS: i64 = 60 * 60 * 1000;
/// O protocolo do processo, que ninguém pediu.
const LIFECYCLE: [&str; 2] = ["initialize", "shutdown"];

pub const LIFE_START: &str = "start";
pub const LIFE_CRASH: &str = "crash";
pub const LIFE_START_FAILED: &str = "start_failed";

/// O que foi medido.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum UsageKind {
    /// Um pedido do daemon ao plugin; o nome é o método.
    Request,
    /// Um pedido do plugin que sai pelo daemon; o nome é o domínio (ou `server` e `cli`, o serviço local de um oficial).
    Http,
    /// O processo: [`LIFE_START`], [`LIFE_CRASH`], [`LIFE_START_FAILED`].
    Life,
}

impl UsageKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Request => "request",
            Self::Http => "http",
            Self::Life => "life",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        [Self::Request, Self::Http, Self::Life].into_iter().find(|k| k.as_str() == text)
    }
}

/// Quem causou o pedido.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts", rename = "PluginUsageOrigin")]
#[serde(rename_all = "snake_case")]
pub enum UsageOrigin {
    /// Uma tela do app ou a `av`.
    App,
    Agent,
    Bot,
    Workflow,
    /// A sincronização de itens com o serviço de fora.
    Sync,
    /// As vigias de pull requests e de itens.
    Watch,
    Plugin,
    /// Um sistema de fora, com token de escopo.
    External,
    /// O próprio daemon, ou uma origem que não deu para saber.
    System,
    /// O plugin atendia pedidos de origens diferentes ao mesmo tempo.
    Mixed,
}

/// Como o pedido acabou.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts", rename = "PluginUsageOutcome")]
#[serde(rename_all = "snake_case")]
pub enum UsageOutcome {
    Ok,
    /// O serviço respondeu que não (não existe, conflito, pedido inválido): nada está quebrado.
    Rejected,
    /// Quem pediu desistiu antes da resposta.
    Canceled,
    /// O serviço local do plugin não está instalado ou configurado nesta máquina.
    NotReady,
    Login,
    Forbidden,
    RateLimited,
    Network,
    Timeout,
    Crashed,
    /// O daemon não deixou: domínio fora da lista, pedidos demais.
    Refused,
    Service,
}

impl UsageOrigin {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::App => "app",
            Self::Agent => "agent",
            Self::Bot => "bot",
            Self::Workflow => "workflow",
            Self::Sync => "sync",
            Self::Watch => "watch",
            Self::Plugin => "plugin",
            Self::External => "external",
            Self::System => "system",
            Self::Mixed => "mixed",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        serde_json::from_value(text.into()).ok()
    }
}

impl UsageOutcome {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::Rejected => "rejected",
            Self::Canceled => "canceled",
            Self::NotReady => "not_ready",
            Self::Login => "login",
            Self::Forbidden => "forbidden",
            Self::RateLimited => "rate_limited",
            Self::Network => "network",
            Self::Timeout => "timeout",
            Self::Crashed => "crashed",
            Self::Refused => "refused",
            Self::Service => "service",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        serde_json::from_value(text.into()).ok()
    }

    pub fn is_failure(self) -> bool {
        !matches!(self, Self::Ok | Self::Rejected | Self::Canceled | Self::NotReady)
    }

    /// Com mais de um problema aberto, o primeiro é o que o usuário resolve.
    fn priority(self) -> u8 {
        match self {
            Self::Login => 0,
            Self::RateLimited => 1,
            Self::Network => 2,
            Self::Crashed => 3,
            Self::Timeout => 4,
            Self::Forbidden => 5,
            Self::Refused => 6,
            _ => 7,
        }
    }
}

impl UsageOrigin {
    /// Ninguém está esperando a resposta: dá para adiar.
    pub fn is_background(self) -> bool {
        matches!(self, Self::Watch | Self::Sync | Self::Bot)
    }
}

/// O que separa uma contagem de outra dentro da mesma hora.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct UsageKey {
    /// Horas desde 1970, em UTC.
    pub hour: i64,
    pub plugin: String,
    pub version: String,
    pub kind: UsageKind,
    pub name: String,
    pub origin: UsageOrigin,
    pub outcome: UsageOutcome,
    /// O status HTTP ou o código do erro do protocolo; 0 sem nenhum.
    pub code: i64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct UsageCount {
    pub calls: u64,
    pub total_us: u64,
    pub max_us: u64,
    /// Pedidos que o plugin atendeu sem nenhum outro ao mesmo tempo: só deles dá para dizer que HTTP foi de quem, e
    /// `solo_us`, `http_calls` e `http_us` somam só esses.
    pub solo: u64,
    pub solo_us: u64,
    pub http_calls: u64,
    /// Tempo com pelo menos um HTTP aberto.
    pub http_us: u64,
    /// Milissegundos desde 1970.
    pub last_ms: i64,
}

impl UsageCount {
    pub fn add(&mut self, other: &Self) {
        self.calls += other.calls;
        self.total_us += other.total_us;
        self.max_us = self.max_us.max(other.max_us);
        self.solo += other.solo;
        self.solo_us += other.solo_us;
        self.http_calls += other.http_calls;
        self.http_us += other.http_us;
        self.last_ms = self.last_ms.max(other.last_ms);
    }
}

pub fn hour_of(at: DateTime<Utc>) -> i64 {
    at.timestamp().div_euclid(3600)
}

/// O limite de uso que o serviço informou na última resposta.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct PluginLimit {
    pub host: String,
    /// O grupo de pedidos que divide o limite, no nome que o serviço dá; vazio se ele não diz.
    pub resource: String,
    pub limit: u64,
    pub remaining: u64,
    pub reset_at: Option<DateTime<Utc>>,
    pub seen_at: DateTime<Utc>,
}

impl PluginLimit {
    fn expired(&self, now: DateTime<Utc>) -> bool {
        // Sem a hora de renovar, uma hora depois o número já não diz nada.
        self.reset_at.unwrap_or(self.seen_at + Duration::hours(1)) <= now
    }

    /// Menos de um décimo sobrando, e a renovação demora.
    fn low(&self, now: DateTime<Utc>) -> bool {
        self.remaining.saturating_mul(10) < self.limit && self.reset_at.is_none_or(|at| at - now > Duration::minutes(LONG_WINDOW_MINUTES))
    }

    fn left(&self) -> f64 {
        self.remaining as f64 / self.limit.max(1) as f64
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum PluginHealth {
    Ok,
    Attention,
    /// O processo não roda: bloqueado, ou desistiu depois de cair.
    Stopped,
    /// O serviço local do plugin não está instalado ou configurado nesta máquina.
    NotReady,
    /// Ninguém pediu nada no período.
    Unused,
}

/// O motivo de um plugin não estar bem.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PluginProblem {
    /// O último pedido falhou, e nenhum deu certo depois. `host`: o domínio, quando foi no HTTP.
    Failing { outcome: UsageOutcome, host: Option<String>, at: DateTime<Utc> },
    LimitLow { limit: PluginLimit },
    Unstable { crashes: u64 },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct PluginOriginCount {
    pub origin: UsageOrigin,
    pub calls: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct PluginFailureCount {
    pub outcome: UsageOutcome,
    pub calls: u64,
}

/// Um plugin nas últimas [`SUMMARY_HOURS`] horas.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct PluginUsage {
    pub plugin: String,
    pub health: PluginHealth,
    pub problem: Option<PluginProblem>,
    /// Os limites que ainda valem, do mais apertado para o mais folgado.
    pub limits: Vec<PluginLimit>,
    pub requests: u64,
    pub http_requests: u64,
    /// De onde vieram os `requests`, da maior para a menor.
    pub origins: Vec<PluginOriginCount>,
    /// Os `requests` que falharam, por causa.
    pub failures: Vec<PluginFailureCount>,
    pub crashes: u64,
    /// O limite do serviço acabou: as consultas automáticas ao plugin voltam nesta hora.
    pub paused_until: Option<DateTime<Utc>>,
}

/// A resposta de `GET /api/plugin-usage`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct PluginUsageReport {
    /// Por quantos dias as contagens ficam guardadas. 0: a medição está desligada.
    pub keep_days: u32,
    pub plugins: Vec<PluginUsage>,
}

fn sorted<K: Copy + Ord>(counts: BTreeMap<K, u64>) -> Vec<(K, u64)> {
    let mut list: Vec<_> = counts.into_iter().collect();
    list.sort_by_key(|(key, calls)| (std::cmp::Reverse(*calls), *key));
    list
}

/// O que o daemon sabe agora e não está nas contagens.
#[derive(Debug, Default)]
pub struct Live {
    /// O hospedeiro desistiu do plugin.
    pub down: bool,
    /// Quando renova o limite que acabou, por domínio.
    pub renews: BTreeMap<String, DateTime<Utc>>,
}

/// O último resultado de um grupo, se foi uma falha que ainda vale. Quem desistiu não diz nada sobre o plugin.
fn failing<'a>(rows: impl Iterator<Item = &'a (UsageKey, UsageCount)>, renews: Option<DateTime<Utc>>, now: DateTime<Utc>) -> Option<&'a (UsageKey, UsageCount)> {
    let renewed = |count: &UsageCount| renews.map_or(now.timestamp_millis() - count.last_ms > RENEWED_MS, |at| at <= now);
    rows.filter(|(key, _)| !matches!(key.outcome, UsageOutcome::Canceled | UsageOutcome::NotReady))
        // No mesmo milissegundo, vale o que deu certo.
        .max_by_key(|(key, count)| (count.last_ms, !key.outcome.is_failure()))
        .filter(|(key, count)| key.outcome.is_failure() && !(key.outcome == UsageOutcome::RateLimited && renewed(count)))
}

/// Resume as contagens de um plugin.
pub fn summarize(plugin: &str, rows: &[(UsageKey, UsageCount)], limits: Vec<PluginLimit>, live: &Live, now: DateTime<Utc>) -> PluginUsage {
    let asked = |key: &UsageKey| key.kind == UsageKind::Request && !LIFECYCLE.contains(&key.name.as_str());
    let (mut origins, mut failures) = (BTreeMap::new(), BTreeMap::new());
    let (mut requests, mut http_requests, mut crashes) = (0, 0, 0);
    for (key, count) in rows {
        match key.kind {
            UsageKind::Http => http_requests += count.calls,
            UsageKind::Life if key.name == LIFE_CRASH => crashes += count.calls,
            _ if asked(key) => {
                requests += count.calls;
                *origins.entry(key.origin).or_default() += count.calls;
                if key.outcome.is_failure() {
                    *failures.entry(key.outcome).or_default() += count.calls;
                }
            }
            _ => {}
        }
    }
    let mut limits: Vec<_> = limits.into_iter().filter(|l| !l.expired(now)).collect();
    limits.sort_by(|a, b| a.left().total_cmp(&b.left()).then_with(|| (&a.host, &a.resource).cmp(&(&b.host, &b.resource))));

    // Cada domínio responde por si: o login de um servidor da empresa não se resolve com o do site público.
    let hosts: std::collections::BTreeSet<_> = rows.iter().filter(|(k, _)| k.kind == UsageKind::Http).map(|(k, _)| &k.name).collect();
    // Um domínio não liberado não tem nome, e nenhum sucesso cairia no grupo dele: vale o de qualquer outro domínio.
    let of = |(key, _): &&(UsageKey, UsageCount), host: &str| {
        key.kind == UsageKind::Http && (key.name == host || host.is_empty() && key.outcome == UsageOutcome::Ok)
    };
    let mut open: Vec<_> = hosts.into_iter().filter_map(|host| failing(rows.iter().filter(|row| of(row, host)), live.renews.get(host).copied(), now)).collect();
    open.extend(failing(rows.iter().filter(|(k, _)| asked(k)), live.renews.values().max().copied(), now));
    let worst = open.into_iter().min_by_key(|(key, count)| (key.outcome.priority(), key.kind != UsageKind::Http, -count.last_ms));
    let problem = worst
        .map(|(key, count)| PluginProblem::Failing {
            outcome: key.outcome,
            // Sem nome: um domínio que não está liberado.
            host: (key.kind == UsageKind::Http && !key.name.is_empty()).then(|| key.name.clone()),
            at: DateTime::from_timestamp_millis(count.last_ms).unwrap_or(now),
        })
        .or_else(|| limits.iter().find(|l| l.low(now)).map(|l| PluginProblem::LimitLow { limit: l.clone() }))
        .or_else(|| (crashes >= UNSTABLE_CRASHES).then_some(PluginProblem::Unstable { crashes }));
    // Não é defeito, mas também não está funcionando: vale o último pedido.
    let missing = rows.iter().filter(|(k, _)| asked(k) && k.outcome != UsageOutcome::Canceled).max_by_key(|(_, c)| c.last_ms)
        .is_some_and(|(k, _)| k.outcome == UsageOutcome::NotReady);
    let health = match () {
        () if live.down => PluginHealth::Stopped,
        () if problem.is_some() => PluginHealth::Attention,
        () if requests == 0 && http_requests == 0 => PluginHealth::Unused,
        () if missing => PluginHealth::NotReady,
        () => PluginHealth::Ok,
    };
    PluginUsage {
        plugin: plugin.to_owned(),
        health,
        problem,
        limits,
        requests,
        http_requests,
        origins: sorted(origins).into_iter().map(|(origin, calls)| PluginOriginCount { origin, calls }).collect(),
        failures: sorted(failures).into_iter().map(|(outcome, calls)| PluginFailureCount { outcome, calls }).collect(),
        crashes,
        paused_until: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use UsageKind::{Http, Life, Request};
    use UsageOutcome::{Canceled, Login, Network, NotReady, Ok as Fine, Rejected, Service};

    fn now() -> DateTime<Utc> {
        "2026-12-29T12:30:00Z".parse().unwrap()
    }

    /// `ago`: há quantos minutos foi a última vez.
    fn row(kind: UsageKind, name: &str, outcome: UsageOutcome, calls: u64, ago: i64) -> (UsageKey, UsageCount) {
        let at = now() - Duration::minutes(ago);
        let key = UsageKey { hour: hour_of(at), plugin: "p".into(), version: "1".into(), kind, name: name.into(), origin: UsageOrigin::App, outcome, code: 0 };
        (key, UsageCount { calls, last_ms: at.timestamp_millis(), ..Default::default() })
    }

    fn limit(remaining: u64, limit: u64, minutes: i64) -> PluginLimit {
        PluginLimit { host: "api".into(), resource: "core".into(), limit, remaining, reset_at: Some(now() + Duration::minutes(minutes)), seen_at: now() }
    }

    fn health(rows: &[(UsageKey, UsageCount)]) -> PluginUsage {
        summarize("p", rows, Vec::new(), &Live::default(), now())
    }

    #[test]
    fn a_ultima_vez_de_cada_dominio_decide_e_o_login_vem_antes() {
        let failed = [row(Http, "a.com", Fine, 9, 30), row(Http, "a.com", Login, 1, 5), row(Http, "b.com", Network, 1, 1), row(Http, "b.com", Fine, 1, 3)];
        let out = health(&failed);
        assert_eq!(out.health, PluginHealth::Attention);
        assert!(matches!(out.problem, Some(PluginProblem::Failing { outcome: Login, host: Some(h), .. }) if h == "a.com"));

        let back = [row(Http, "a.com", Login, 40, 30), row(Http, "a.com", Fine, 1, 5)];
        assert_eq!((health(&back).health, health(&back).problem), (PluginHealth::Ok, None), "voltou a funcionar");
    }

    #[test]
    fn o_que_nao_e_defeito_nao_chama_atencao() {
        let rows = [row(Request, "pulls/view", Rejected, 3, 1), row(Request, "pulls/view", Canceled, 1, 0), row(Request, "tools/list", NotReady, 1, 2)];
        let out = health(&rows);
        assert_eq!(health(&rows[1..]).health, PluginHealth::NotReady, "não instalado não é funcionando");
        assert_eq!((out.health, out.requests, out.failures.len()), (PluginHealth::Ok, 5, 0));
        assert_eq!(health(&[row(Request, "initialize", Fine, 1, 1), row(Life, LIFE_START, Fine, 1, 1)]).health, PluginHealth::Unused);
        assert_eq!(summarize("p", &[], Vec::new(), &Live { down: true, ..Default::default() }, now()).health, PluginHealth::Stopped);
    }

    #[test]
    fn um_pedido_que_deu_certo_encerra_a_falha_de_outro_metodo() {
        let rows = [row(Request, "pulls/publish", Service, 1, 10), row(Request, "pulls/list", Fine, 1, 2)];
        assert_eq!(health(&rows).health, PluginHealth::Ok);
        assert_eq!(health(&rows[..1]).health, PluginHealth::Attention);
        assert_eq!(health(&rows).failures, [PluginFailureCount { outcome: Service, calls: 1 }], "a contagem continua");
    }

    #[test]
    fn limite_baixo_so_quando_a_renovacao_demora() {
        let with = |l: PluginLimit| summarize("p", &[row(Http, "api", Fine, 1, 1)], vec![limit(4000, 5000, 40), l], &Live::default(), now());
        assert!(matches!(with(limit(340, 5000, 40)).problem, Some(PluginProblem::LimitLow { limit }) if limit.remaining == 340));
        assert_eq!(with(limit(1, 30, 1)).health, PluginHealth::Ok, "renova em um minuto");
        assert_eq!(with(limit(0, 5000, -1)).limits.len(), 1, "o que já renovou sai");
        assert_eq!(with(limit(900, 5000, 40)).limits[0].remaining, 900, "o mais apertado primeiro");
    }

    #[test]
    fn o_limite_que_acabou_ha_mais_de_uma_hora_ja_renovou() {
        assert_eq!(health(&[row(Http, "a", UsageOutcome::RateLimited, 1, 50)]).health, PluginHealth::Attention);
        assert_eq!(health(&[row(Http, "a", UsageOutcome::RateLimited, 1, 70)]).health, PluginHealth::Ok);
        // O serviço disse quando: a hora dele vale mais que a regra geral.
        let known = |ago, minutes: i64| {
            let live = Live { renews: [("a".to_owned(), now() + Duration::minutes(minutes))].into(), ..Default::default() };
            summarize("p", &[row(Http, "a", UsageOutcome::RateLimited, 1, ago), row(Request, "x", UsageOutcome::RateLimited, 1, ago)], Vec::new(), &live, now()).health
        };
        assert_eq!((known(5, -4), known(70, 10)), (PluginHealth::Ok, PluginHealth::Attention));
    }

    #[test]
    fn o_dominio_recusado_deixa_de_ser_problema_quando_outro_pedido_passa() {
        let refused = row(Http, "", UsageOutcome::Refused, 1, 10);
        assert!(matches!(health(std::slice::from_ref(&refused)).problem, Some(PluginProblem::Failing { outcome: UsageOutcome::Refused, host: None, .. })));
        assert_eq!(health(&[refused.clone(), row(Http, "a.com", Fine, 1, 2)]).health, PluginHealth::Ok);
        assert_eq!(health(&[refused, row(Http, "a.com", Fine, 1, 20)]).health, PluginHealth::Attention);
    }

    #[test]
    fn quedas_repetidas_sao_instabilidade() {
        assert_eq!(health(&[row(Life, LIFE_CRASH, UsageOutcome::Crashed, 3, 90)]).problem, Some(PluginProblem::Unstable { crashes: 3 }));
        assert_eq!(health(&[row(Life, LIFE_CRASH, UsageOutcome::Crashed, 2, 90), row(Http, "a", Fine, 1, 1)]).health, PluginHealth::Ok);
    }

    #[test]
    fn os_nomes_gravados_voltam_iguais() {
        for kind in [Request, Http, Life] {
            assert_eq!(UsageKind::parse(kind.as_str()), Some(kind));
        }
        use UsageOrigin as O;
        for origin in [O::App, O::Agent, O::Bot, O::Workflow, O::Sync, O::Watch, O::Plugin, O::External, O::System, O::Mixed] {
            assert_eq!(O::parse(origin.as_str()), Some(origin));
        }
        use UsageOutcome as R;
        for outcome in [R::Ok, R::Rejected, R::Canceled, R::NotReady, R::Login, R::Forbidden, R::RateLimited, R::Network, R::Timeout, R::Crashed, R::Refused, R::Service] {
            assert_eq!(R::parse(outcome.as_str()), Some(outcome));
        }
    }
}
