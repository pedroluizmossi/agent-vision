//! Mede o que passa entre o daemon e cada plugin (ADR 0080). O plugin não participa: não há método nem capacidade para isso.
//!
//! - **Dois pontos de medida:** o pedido ao plugin ([`Recorder::request`], em `rpc.rs`) e o que ele pede para fora pelo daemon
//!   ([`Recorder::http`], em `host.rs`). O que um plugin de fora faz com a rede do próprio sandbox não aparece.
//! - **Uma medida largada no meio conta como cancelada**: o pedido mais lento costuma ser o de quem desistiu dele.
//! - **De quem é cada HTTP?** O protocolo não diz qual pedido o causou. Com um pedido só em andamento, é dele; com vários, só a
//!   origem em comum e a causa em comum são aproveitadas ([`Flight`]), e nada é atribuído no chute.
//! - **As contagens ficam em memória** e vão para o banco a cada [`FLUSH`], antes de uma leitura e no desligamento.
//! - **O limite do serviço acabou? As consultas automáticas param** ([`Telemetry::paused`]) até ele renovar: vigias, sincronização e
//!   bots gastariam pedidos que já se sabe que falham. Telas, agents e workflows seguem, porque alguém espera a resposta, e o
//!   primeiro que der certo encerra a pausa. O que pausa é o limite ([`Bucket`]), e não o método que o esgotou: um serviço tem
//!   limites diferentes para pedidos diferentes, e o daemon aprende com as respostas quais métodos gastam cada um.
//! - O nome é sempre um método do protocolo ou um domínio liberado. **Texto que o plugin escolhe não vira nome**: um domínio
//!   fora da lista é contado sem nome.

use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use av_core::Manager;
use av_core::diagnostics::{self, Diagnostics};
use av_core::plugin_usage::{Live, PluginLimit, PluginUsage, PluginUsageReport, UsageCount, UsageKey, UsageKind, UsageOrigin, UsageOutcome, hour_of, summarize};
use chrono::{DateTime, Utc};
use reqwest::header::HeaderMap;
use serde_json::{Value, json};

use super::manifest::RateLimit;
use super::registry::Runtime;
use super::rpc::{self, RpcError};

pub(super) const FLUSH: Duration = Duration::from_secs(30);
/// Contagens diferentes à espera de gravar; o que passa disso não é contado.
const MAX_PENDING: usize = 4096;
/// Sem o serviço dizer até quando, a espera depois de um limite esgotado; e o teto do que ele diz.
const PAUSE: Duration = Duration::from_secs(60);
const MAX_PAUSE: Duration = Duration::from_secs(60 * 60);
/// Limites guardados por plugin e domínio (o nome do grupo vem do serviço).
const MAX_RESOURCES: usize = 16;
/// Um serviço que diz renovar depois disto está falando de outra coisa.
const MAX_RESET_DAYS: i64 = 31;

/// Um limite de uso: o domínio e o grupo de pedidos que o divide, no nome que o serviço dá.
type Bucket = (String, String);

pub(crate) struct Telemetry {
    manager: Manager,
    on: AtomicBool,
    state: Mutex<State>,
    /// Uma gravação de cada vez, para quem lê depois de gravar ver tudo.
    writing: Mutex<()>,
}

#[derive(Default)]
struct State {
    counts: HashMap<UsageKey, UsageCount>,
    /// Plugin, domínio e grupo.
    limits: HashMap<(String, String, String), PluginLimit>,
    flights: HashMap<Arc<str>, Flight>,
    /// Os limites que acabaram e quando renovam. O que já passou fica, para o resumo saber que renovou; sai quando um pedido dá
    /// certo. Vale também com a medição desligada.
    pauses: HashMap<(Arc<str>, Bucket), DateTime<Utc>>,
    /// Por plugin e método.
    methods: HashMap<(Arc<str>, String), Method>,
}

/// O que se aprendeu de um método do protocolo.
#[derive(Default)]
struct Method {
    /// Os limites que as respostas mostraram que ele gasta.
    spends: std::collections::HashSet<Bucket>,
    /// Uma consulta automática já o pediu.
    background: bool,
}

/// O que um plugin está atendendo agora.
#[derive(Default)]
struct Flight {
    next: u64,
    requests: BTreeMap<u64, Request>,
    http_open: u32,
    http_since: Option<Instant>,
}

struct Request {
    method: String,
    origin: UsageOrigin,
    solo: bool,
    http_calls: u64,
    http: Duration,
    /// A causa das falhas de HTTP vistas durante o pedido; `Some(None)`: houve mais de uma.
    cause: Option<Option<UsageOutcome>>,
    /// Uma resposta disse que não sobrou nada. O GraphQL do GitHub recusa assim, com status 200.
    spent: bool,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

impl Telemetry {
    pub(super) fn new(manager: Manager) -> Arc<Self> {
        let on = manager.plugin_usage_days().unwrap_or(0) > 0;
        Arc::new(Self { manager, on: AtomicBool::new(on), state: Mutex::default(), writing: Mutex::default() })
    }

    pub(super) fn recorder(self: &Arc<Self>, plugin: &str, version: &str) -> Recorder {
        Recorder { telemetry: self.clone(), plugin: plugin.into(), version: version.into() }
    }

    /// Grava o que está em memória. Bloqueia: fora do runtime.
    pub(super) fn flush(&self) {
        let _writing = lock(&self.writing);
        let (counts, limits) = {
            let mut state = lock(&self.state);
            (std::mem::take(&mut state.counts), std::mem::take(&mut state.limits))
        };
        if counts.is_empty() && limits.is_empty() {
            return;
        }
        let counts: Vec<_> = counts.into_iter().collect();
        let limits: Vec<_> = limits.into_iter().map(|((plugin, ..), limit)| (plugin, limit)).collect();
        if let Err(e) = self.manager.add_plugin_usage(&counts, &limits) {
            tracing::warn!("plugins: não deu para gravar o uso: {e}");
            // Volta para a próxima tentativa.
            let mut state = lock(&self.state);
            for (key, count) in counts {
                state.add(key, &count);
            }
        }
    }

    /// Até quando as consultas automáticas dos métodos escolhidos esperam o limite do serviço renovar.
    pub(crate) fn paused(&self, plugin: &str, wanted: impl Fn(&str) -> bool) -> Option<DateTime<Utc>> {
        lock(&self.state).paused(plugin, |method, _| wanted(method))
    }

    /// O que só a memória sabe do plugin: os limites que acabaram e a pausa das consultas automáticas que ele já recebeu.
    fn live(&self, plugin: &str) -> (Live, Option<DateTime<Utc>>) {
        let state = lock(&self.state);
        let mut live = Live::default();
        for ((_, (host, _)), until) in state.pauses.iter().filter(|((p, _), _)| **p == *plugin) {
            live.renews.entry(host.clone()).and_modify(|at| *at = (*at).max(*until)).or_insert(*until);
        }
        (live, state.paused(plugin, |_, method| method.background))
    }

    /// Troca por quantos dias guardar (0 desliga e apaga). Bloqueia: fora do runtime.
    pub(crate) fn set_days(&self, days: u32) -> Result<(), av_core::ManagerError> {
        self.flush();
        let _writing = lock(&self.writing);
        self.manager.set_plugin_usage_days(days)?;
        self.on.store(days > 0, Ordering::Relaxed);
        if days == 0 {
            let mut state = lock(&self.state);
            state.counts.clear();
            state.limits.clear();
        }
        Ok(())
    }
}

impl State {
    fn paused(&self, plugin: &str, wanted: impl Fn(&str, &Method) -> bool) -> Option<DateTime<Utc>> {
        let now = Utc::now();
        let spends = self.methods.iter().filter(|((p, name), method)| **p == *plugin && wanted(name, method)).flat_map(|((p, _), m)| m.spends.iter().map(move |b| (p, b)));
        spends.filter_map(|(p, bucket)| self.pauses.get(&(p.clone(), bucket.clone())).copied()).filter(|until| *until > now).max()
    }

    fn add(&mut self, key: UsageKey, count: &UsageCount) {
        if self.counts.len() < MAX_PENDING || self.counts.contains_key(&key) {
            self.counts.entry(key).or_default().add(count);
        }
    }
}

/// Mede um plugin, na versão que está rodando.
#[derive(Clone)]
pub(crate) struct Recorder {
    telemetry: Arc<Telemetry>,
    plugin: Arc<str>,
    version: Arc<str>,
}

impl Recorder {
    fn add(&self, state: &mut State, kind: UsageKind, name: &str, origin: UsageOrigin, (outcome, code): (UsageOutcome, i64), mut count: UsageCount) {
        if !self.telemetry.on.load(Ordering::Relaxed) {
            return;
        }
        let now = Utc::now();
        count.last_ms = now.timestamp_millis();
        let key = UsageKey {
            hour: hour_of(now), plugin: self.plugin.to_string(), version: self.version.to_string(), kind, name: name.to_owned(), origin, outcome, code,
        };
        state.add(key, &count);
    }

    /// Algo que aconteceu com o processo (`LIFE_*`).
    pub(super) fn life(&self, name: &str, outcome: UsageOutcome) {
        let mut state = lock(&self.telemetry.state);
        self.add(&mut state, UsageKind::Life, name, UsageOrigin::System, (outcome, 0), UsageCount { calls: 1, ..Default::default() });
    }

    /// Começa a medir um pedido ao plugin.
    pub(super) fn request(&self, method: &str) -> RequestSpan {
        let origin = av_core::origin::current();
        let mut state = lock(&self.telemetry.state);
        if origin.is_background() {
            state.methods.entry((self.plugin.clone(), method.to_owned())).or_default().background = true;
        }
        let flight = state.flights.entry(self.plugin.clone()).or_default();
        let solo = flight.requests.is_empty() && flight.http_open == 0;
        flight.requests.values_mut().for_each(|r| r.solo = false);
        let id = flight.next;
        flight.next += 1;
        flight.requests.insert(id, Request { method: method.to_owned(), origin, solo, http_calls: 0, http: Duration::ZERO, cause: None, spent: false });
        RequestSpan { recorder: self.clone(), id, method: method.to_owned(), started: Instant::now(), over: false }
    }

    /// Começa a medir um pedido do plugin para fora.
    pub(super) fn http(&self) -> HttpSpan {
        let mut state = lock(&self.telemetry.state);
        let flight = state.flights.entry(self.plugin.clone()).or_default();
        let mut origins = flight.requests.values().map(|r| r.origin);
        let origin = match origins.next() {
            None => UsageOrigin::System,
            Some(first) if origins.all(|o| o == first) => first,
            Some(_) => UsageOrigin::Mixed,
        };
        flight.requests.values_mut().filter(|r| r.solo).for_each(|r| r.http_calls += 1);
        flight.http_open += 1;
        flight.http_since.get_or_insert_with(Instant::now);
        HttpSpan { recorder: self.clone(), origin, started: Instant::now(), over: false }
    }

    /// Acerta a pausa das consultas automáticas com uma resposta de `host`. Chame com o pedido ao plugin ainda aberto.
    pub(super) fn pace(&self, host: &str, outcome: UsageOutcome, names: Option<&RateLimit>, headers: &HeaderMap) {
        let now = Utc::now();
        let left = names.and_then(|names| number(headers, &names.remaining));
        let until = (outcome == UsageOutcome::RateLimited || left == Some(0)).then(|| renews_at(names, headers, now));
        let bucket: Bucket = (host.to_owned(), names.map(|names| resource_of(names, headers)).unwrap_or_default());
        let mut guard = lock(&self.telemetry.state);
        let state = &mut *guard;
        if let Some(flight) = state.flights.get_mut(&self.plugin) {
            // Com métodos diferentes ao mesmo tempo, não se sabe de qual foi a resposta.
            let mut names = flight.requests.values().map(|r| &r.method);
            if let Some(method) = names.next().filter(|first| names.all(|m| m == *first)).cloned() {
                flight.requests.values_mut().for_each(|r| r.spent |= until.is_some());
                let spends = &mut state.methods.entry((self.plugin.clone(), method)).or_default().spends;
                if spends.len() < MAX_RESOURCES {
                    spends.insert(bucket.clone());
                }
            }
        }
        let known = state.pauses.keys().filter(|(plugin, (h, _))| *plugin == self.plugin && h == host).count();
        let key = (self.plugin.clone(), bucket);
        match until {
            Some(until) if known < MAX_RESOURCES || state.pauses.contains_key(&key) => drop(state.pauses.insert(key, until)),
            None if outcome == UsageOutcome::Ok => drop(state.pauses.remove(&key)),
            _ => {}
        }
    }

    /// O limite que veio nos cabeçalhos de uma resposta, com os nomes do manifesto.
    pub(super) fn limit(&self, host: &str, names: Option<&RateLimit>, headers: &HeaderMap) {
        let Some(limit) = names.and_then(|names| read_limit(host, names, headers, Utc::now())) else { return };
        if !self.telemetry.on.load(Ordering::Relaxed) {
            return;
        }
        let mut state = lock(&self.telemetry.state);
        let key = (self.plugin.to_string(), host.to_owned(), limit.resource.clone());
        let known = state.limits.keys().filter(|(plugin, h, _)| **plugin == *self.plugin && h == host).count();
        if known < MAX_RESOURCES || state.limits.contains_key(&key) {
            state.limits.insert(key, limit);
        }
    }
}

/// Um pedido ao plugin em andamento.
pub(super) struct RequestSpan {
    recorder: Recorder,
    id: u64,
    method: String,
    started: Instant,
    over: bool,
}

impl RequestSpan {
    pub(super) fn finish(mut self, reply: &Result<Value, RpcError>) {
        self.end(Some(reply));
    }

    fn end(&mut self, reply: Option<&Result<Value, RpcError>>) {
        if std::mem::replace(&mut self.over, true) {
            return;
        }
        let took = self.started.elapsed();
        let mut state = lock(&self.recorder.telemetry.state);
        let Some(flight) = state.flights.get_mut(&self.recorder.plugin) else { return };
        let Some(mut request) = flight.requests.remove(&self.id) else { return };
        if let Some(since) = flight.http_since {
            request.http += since.elapsed();
        }
        // O plugin conta a falha do jeito dele; a causa é a que o daemon viu no HTTP.
        let seen = request.cause.flatten().or((request.cause.is_none() && request.spent).then_some(UsageOutcome::RateLimited));
        let result = match reply {
            None => (UsageOutcome::Canceled, 0),
            Some(Ok(value)) if value["isError"] == true => (seen.unwrap_or(UsageOutcome::Rejected), 0),
            Some(Ok(_)) => (UsageOutcome::Ok, 0),
            Some(Err(e)) => match outcome(e) {
                // A recusa também: o plugin costuma repassar o código que recebeu do daemon.
                vague @ (UsageOutcome::Service | UsageOutcome::Refused) => (seen.unwrap_or(vague), e.code),
                known => (known, e.code),
            },
        };
        let us = micros(took);
        let mut count = UsageCount { calls: 1, total_us: us, max_us: us, ..Default::default() };
        if request.solo {
            // O HTTP que começou antes do pedido (sobrou de outro) não pode passar do tempo dele.
            (count.solo, count.solo_us, count.http_calls, count.http_us) = (1, us, request.http_calls, micros(request.http).min(us));
        }
        let result = (result.0, known_code(result.1));
        self.recorder.add(&mut state, UsageKind::Request, &self.method, request.origin, result, count);
    }
}

impl Drop for RequestSpan {
    fn drop(&mut self) {
        self.end(None);
    }
}

/// Um pedido do plugin para fora em andamento.
pub(super) struct HttpSpan {
    recorder: Recorder,
    origin: UsageOrigin,
    started: Instant,
    over: bool,
}

impl HttpSpan {
    /// `name`: o domínio, ou vazio se ele não está liberado.
    pub(super) fn finish(mut self, name: &str, outcome: UsageOutcome, code: i64) {
        self.end(name, outcome, code);
    }

    fn end(&mut self, name: &str, outcome: UsageOutcome, code: i64) {
        if std::mem::replace(&mut self.over, true) {
            return;
        }
        let us = micros(self.started.elapsed());
        let mut state = lock(&self.recorder.telemetry.state);
        if let Some(flight) = state.flights.get_mut(&self.recorder.plugin) {
            flight.http_open = flight.http_open.saturating_sub(1);
            if flight.http_open == 0
                && let Some(since) = flight.http_since.take()
            {
                flight.requests.values_mut().for_each(|r| r.http += since.elapsed());
            }
            if outcome.is_failure() {
                for request in flight.requests.values_mut() {
                    request.cause = Some(match request.cause {
                        None => Some(outcome),
                        Some(before) => before.filter(|b| *b == outcome),
                    });
                }
            }
        }
        self.recorder.add(&mut state, UsageKind::Http, name, self.origin, (outcome, code), UsageCount { calls: 1, total_us: us, max_us: us, ..Default::default() });
    }
}

impl Drop for HttpSpan {
    fn drop(&mut self) {
        self.end("", UsageOutcome::Canceled, 0);
    }
}

impl super::host::Hosts {
    /// Como estão os plugins ligados.
    pub(crate) async fn usage_report(self: &Arc<Self>) -> Result<PluginUsageReport, String> {
        let hosts = self.clone();
        tokio::task::spawn_blocking(move || {
            hosts.telemetry.flush();
            let manager = &hosts.telemetry.manager;
            let keep_days = manager.plugin_usage_days().map_err(|e| e.to_string())?;
            let (counts, limits) = manager.recent_plugin_usage().map_err(|e| e.to_string())?;
            let now = Utc::now();
            let plugins = hosts.enabled().map_err(|e| e.to_string())?.into_iter().map(|id| {
                let counts: Vec<_> = counts.iter().filter(|(key, _)| key.plugin == id).cloned().collect();
                let limits = limits.iter().filter(|(plugin, _)| *plugin == id).map(|(_, l)| l.clone()).collect();
                let (mut live, paused_until) = hosts.telemetry.live(&id);
                live.down = matches!(hosts.runtime(&id), Some(Runtime::Blocked(_) | Runtime::Crashed(_)));
                PluginUsage { paused_until, ..summarize(&id, &counts, limits, &live, now) }
            });
            Ok(PluginUsageReport { keep_days, plugins: plugins.collect() })
        })
        .await
        .map_err(|e| e.to_string())?
    }
}

impl super::host::Hosts {
    /// O diagnóstico que dá para mandar a outra pessoa ([`av_core::diagnostics`]).
    pub(crate) async fn diagnostics_export(self: &Arc<Self>) -> Result<Diagnostics, String> {
        let report = self.usage_report().await?;
        let manager = self.telemetry.manager.clone();
        tokio::task::spawn_blocking(move || {
            let mut counts = Vec::new();
            for plugin in &report.plugins {
                counts.extend(manager.plugin_usage_of(&plugin.plugin).map_err(|e| e.to_string())?);
            }
            let tools = manager.connection_tool_usage(diagnostics::DAYS).map_err(|e| e.to_string())?;
            Ok(diagnostics::build(env!("CARGO_PKG_VERSION"), Utc::now(), report.keep_days, &report.plugins, &counts, &tools, &officials()))
        })
        .await
        .map_err(|e| e.to_string())?
    }
}

/// Os oficiais e os domínios que o manifesto deles traz por extenso, com o da API (`api.<domínio>`).
fn officials() -> Vec<diagnostics::Official> {
    super::embedded::all().iter().map(|e| {
        let rules = e.manifest.provides.iter().flat_map(|p| &p.rules.remotes);
        let hosts = rules.map(|r| r.host.clone()).filter(|h| !h.contains(['{', '*'])).flat_map(|h| [format!("api.{h}"), h]).collect();
        diagnostics::Official { id: e.manifest.id.clone(), hosts }
    }).collect()
}

/// Um grupo de contagens como o diagnóstico o mostra.
#[derive(Default, serde::Serialize)]
struct Group {
    count: u64,
    errors: u64,
    canceled: u64,
    total_us: u64,
    max_us: u64,
    /// Pedidos medidos sem outro ao mesmo tempo, e o HTTP deles.
    solo: u64,
    solo_us: u64,
    http_calls: u64,
    http_us: u64,
}

impl Group {
    fn add(&mut self, outcome: UsageOutcome, count: &UsageCount) {
        self.count += count.calls;
        self.errors += if outcome.is_failure() { count.calls } else { 0 };
        self.canceled += if outcome == UsageOutcome::Canceled { count.calls } else { 0 };
        self.total_us += count.total_us;
        self.max_us = self.max_us.max(count.max_us);
        self.solo += count.solo;
        self.solo_us += count.solo_us;
        self.http_calls += count.http_calls;
        self.http_us += count.http_us;
    }
}

/// O que está guardado de um plugin: `methods`, `http` (por domínio), `versions` e `life`. Bloqueia: lê o banco.
pub(super) fn details(telemetry: &Telemetry, plugin: &str) -> Result<Value, av_core::ManagerError> {
    telemetry.flush();
    let (mut methods, mut http, mut versions, mut life) =
        (BTreeMap::<String, Group>::new(), BTreeMap::<String, Group>::new(), BTreeMap::<String, Group>::new(), BTreeMap::<String, u64>::new());
    for (key, count) in telemetry.manager.plugin_usage_of(plugin)? {
        match key.kind {
            UsageKind::Life => *life.entry(key.name).or_default() += count.calls,
            UsageKind::Http => http.entry(key.name).or_default().add(key.outcome, &count),
            UsageKind::Request => {
                methods.entry(key.name).or_default().add(key.outcome, &count);
                versions.entry(key.version).or_default().add(key.outcome, &count);
            }
        }
    }
    Ok(json!({ "methods": methods, "http": http, "versions": versions, "life": life }))
}

fn micros(time: Duration) -> u64 {
    u64::try_from(time.as_micros()).unwrap_or(u64::MAX)
}

/// O código como vai para a contagem. Quem o escolhe é o plugin, e cada valor novo seria uma linha: só passam os do contrato.
fn known_code(code: i64) -> i64 {
    match code {
        0 | 400 | 404 | 409 | 410 | super::local::NOT_CONFIGURED => code,
        rpc::METHOD_NOT_FOUND | rpc::INVALID_PARAMS | rpc::INTERNAL | rpc::CLOSED | rpc::TIMEOUT | rpc::BUSY | rpc::REFUSED => code,
        _ => -1,
    }
}

/// O que um erro do protocolo diz sobre o plugin.
pub(super) fn outcome(e: &RpcError) -> UsageOutcome {
    match e.code {
        _ if e.cause.is_some() => e.cause.unwrap_or(UsageOutcome::Service),
        rpc::CLOSED => UsageOutcome::Crashed,
        rpc::TIMEOUT => UsageOutcome::Timeout,
        rpc::REFUSED | rpc::BUSY => UsageOutcome::Refused,
        super::local::NOT_CONFIGURED => UsageOutcome::NotReady,
        400 | 404 | 409 | 410 | rpc::METHOD_NOT_FOUND | rpc::INVALID_PARAMS => UsageOutcome::Rejected,
        _ => UsageOutcome::Service,
    }
}

/// O que o status de uma resposta diz. `headers`: vazio quando quem perguntou não os tem.
pub(super) fn of_status(status: u16, names: Option<&RateLimit>, headers: &HeaderMap) -> UsageOutcome {
    let spent = || headers.contains_key(reqwest::header::RETRY_AFTER) || names.and_then(|n| number(headers, &n.remaining)) == Some(0);
    match status {
        401 => UsageOutcome::Login,
        429 => UsageOutcome::RateLimited,
        403 if spent() => UsageOutcome::RateLimited,
        403 => UsageOutcome::Forbidden,
        400..500 => UsageOutcome::Rejected,
        500.. => UsageOutcome::Service,
        _ => UsageOutcome::Ok,
    }
}

fn number(headers: &HeaderMap, name: &str) -> Option<u64> {
    // Um serviço pode mandar o número com casas decimais.
    let value: f64 = headers.get(name)?.to_str().ok()?.trim().parse().ok()?;
    (value.is_finite() && (0.0..1e15).contains(&value)).then_some(value as u64)
}

/// Instante desde 1970, em segundos ou milissegundos, ou quantos segundos faltam: a ordem de grandeza separa os três.
fn instant(value: u64, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
    let at = match i64::try_from(value).ok()? {
        at if at > 100_000_000_000 => DateTime::from_timestamp_millis(at)?,
        at if at > 1_000_000_000 => DateTime::from_timestamp(at, 0)?,
        secs => now + chrono::Duration::seconds(secs),
    };
    (at - now <= chrono::Duration::days(MAX_RESET_DAYS)).then_some(at)
}

/// O grupo do limite. O nome vem do serviço: o que parece um endereço fica de fora.
fn resource_of(names: &RateLimit, headers: &HeaderMap) -> String {
    let named = names.resource.as_deref().and_then(|name| headers.get(name)?.to_str().ok()).unwrap_or_default();
    if named.contains("//") {
        return String::new();
    }
    named.chars().filter(|c| c.is_ascii_alphanumeric() || "-_. ".contains(*c)).take(60).collect()
}

/// Quando dá para pedir de novo depois de um limite esgotado: o `Retry-After` do serviço, a renovação ou uma espera curta.
fn renews_at(names: Option<&RateLimit>, headers: &HeaderMap, now: DateTime<Utc>) -> DateTime<Utc> {
    let retry = number(headers, reqwest::header::RETRY_AFTER.as_str());
    let reset = names.and_then(|names| number(headers, names.reset.as_deref()?));
    let until = retry.or(reset).and_then(|value| instant(value, now)).filter(|at| *at > now);
    until.unwrap_or(now + PAUSE).min(now + MAX_PAUSE)
}

fn read_limit(host: &str, names: &RateLimit, headers: &HeaderMap, now: DateTime<Utc>) -> Option<PluginLimit> {
    let limit = number(headers, &names.limit).filter(|n| *n > 0)?;
    let remaining = number(headers, &names.remaining)?.min(limit);
    let reset_at = names.reset.as_deref().and_then(|name| instant(number(headers, name)?, now));
    Some(PluginLimit { host: host.to_owned(), resource: resource_of(names, headers), limit, remaining, reset_at, seen_at: now })
}

#[cfg(test)]
mod tests {
    use super::*;
    use av_core::plugin_usage::UsageKind::{Http, Request as Asked};

    fn recorder() -> Recorder {
        Telemetry::new(Manager::new(av_core::Store::in_memory().unwrap()).unwrap()).recorder("p", "1")
    }

    fn rows(r: &Recorder) -> Vec<(UsageKey, UsageCount)> {
        r.telemetry.flush();
        let mut rows = r.telemetry.manager.plugin_usage_of("p").unwrap();
        rows.sort_by(|(a, _), (b, _)| (a.kind, &a.name).cmp(&(b.kind, &b.name)));
        rows
    }

    fn headers(list: &[(&'static str, &str)]) -> HeaderMap {
        list.iter().map(|(k, v)| (reqwest::header::HeaderName::from_static(k), v.parse().unwrap())).collect()
    }

    fn names() -> RateLimit {
        RateLimit { limit: "x-limit".into(), remaining: "x-left".into(), reset: Some("x-reset".into()), resource: Some("x-group".into()) }
    }

    #[tokio::test]
    async fn sozinho_o_pedido_leva_o_http_e_a_causa_dele() {
        let r = recorder();
        av_core::origin::scope(UsageOrigin::Watch, async {
            let request = r.request("pulls/list");
            for (outcome, code) in [(UsageOutcome::Ok, 200), (UsageOutcome::Login, 401)] {
                let http = r.http();
                std::thread::sleep(Duration::from_millis(5));
                http.finish("a.com", outcome, code);
            }
            request.finish(&Err(RpcError::new(rpc::INTERNAL, "segredo do usuário")));
        })
        .await;
        let rows = rows(&r);
        let (key, count) = &rows[0];
        assert_eq!((key.kind, key.outcome, key.origin, key.code), (Asked, UsageOutcome::Login, UsageOrigin::Watch, rpc::INTERNAL));
        assert_eq!((count.calls, count.solo, count.http_calls), (1, 1, 2));
        assert!(count.http_us >= 10_000 && count.http_us <= count.solo_us, "{count:?}");
        assert!(rows[1..].iter().all(|(k, _)| k.kind == Http && k.name == "a.com" && k.origin == UsageOrigin::Watch));
    }

    /// Sem login, o daemon recusa o HTTP e o plugin repassa o código da recusa.
    #[tokio::test]
    async fn a_recusa_que_o_plugin_repassa_fica_com_a_causa_do_daemon() {
        let r = recorder();
        let request = r.request("account/test");
        r.http().finish("a.com", UsageOutcome::Login, 0);
        request.finish(&Err(RpcError::new(rpc::REFUSED, "sem login")));
        r.request("account/test").finish(&Err(RpcError::new(rpc::REFUSED, "sem HTTP nenhum")));
        let outcomes: Vec<_> = rows(&r).iter().filter(|(k, _)| k.kind == Asked).map(|(k, _)| k.outcome).collect();
        assert!(outcomes.len() == 2 && outcomes.contains(&UsageOutcome::Login) && outcomes.contains(&UsageOutcome::Refused), "{outcomes:?}");
    }

    #[tokio::test]
    async fn com_varios_ao_mesmo_tempo_nada_e_atribuido_no_chute() {
        let r = recorder();
        let first = av_core::origin::scope(UsageOrigin::App, async { r.request("a") }).await;
        let second = av_core::origin::scope(UsageOrigin::Agent, async { r.request("b") }).await;
        r.http().finish("a.com", UsageOutcome::Login, 401);
        r.http().finish("b.com", UsageOutcome::Network, 0);
        first.finish(&Err(RpcError::new(rpc::INTERNAL, "x")));
        second.finish(&Ok(Value::Null));
        let rows = rows(&r);
        assert_eq!((rows[0].0.outcome, rows[0].1.solo, rows[0].1.http_calls), (UsageOutcome::Service, 0, 0), "duas causas: nenhuma");
        assert_eq!(rows[1].1.solo, 0);
        assert!(rows[2..].iter().all(|(k, _)| k.origin == UsageOrigin::Mixed));
        // Acabou: o próximo volta a ser medido sozinho.
        r.request("c").finish(&Ok(Value::Null));
        assert_eq!(self::rows(&r).iter().find(|(k, _)| k.name == "c").unwrap().1.solo, 1);
    }

    #[tokio::test]
    async fn largado_no_meio_e_cancelado_e_desligado_nao_grava() {
        let r = recorder();
        drop(r.request("lento"));
        assert_eq!(rows(&r)[0].0.outcome, UsageOutcome::Canceled);
        r.telemetry.set_days(0).unwrap();
        assert!(rows(&r).is_empty(), "desligar apaga");
        r.request("x").finish(&Ok(Value::Null));
        assert!(rows(&r).is_empty());
        r.telemetry.set_days(7).unwrap();
        r.request("x").finish(&Ok(Value::Null));
        assert_eq!(rows(&r).len(), 1);
        assert!(r.telemetry.set_days(9999).is_err());
    }

    #[tokio::test]
    async fn a_pausa_e_do_limite_e_vale_para_todo_metodo_que_o_gasta() {
        let r = recorder();
        let soon = (Utc::now().timestamp() + 600).to_string();
        let answer = |group: &str, left: &str| headers(&[("x-limit", "50"), ("x-left", left), ("x-reset", &soon), ("x-group", group)]);
        let ask = |origin, method: &str, group: &str, left: &str| {
            let request = av_core::origin::sync_scope(origin, || r.request(method));
            r.pace("a.com", UsageOutcome::Ok, Some(&names()), &answer(group, left));
            request.finish(&Ok(Value::Null));
        };
        let paused = |method: &str| r.telemetry.paused("p", |m| m == method).map(|at| (at - Utc::now()).num_seconds());
        let shown = || r.telemetry.live("p").1.is_some();
        ask(UsageOrigin::Watch, "pulls/list", "graphql", "9");
        ask(UsageOrigin::Watch, "work_items/list", "core", "9");
        // Quem esgota é um agent, com outro método: a vigia que gasta o mesmo limite para, e a do outro limite segue.
        ask(UsageOrigin::Agent, "tools/call", "graphql", "0");
        assert!(paused("pulls/list").is_some_and(|s| (590..=600).contains(&s)));
        assert_eq!(paused("work_items/list"), None);
        assert!(shown());
        ask(UsageOrigin::App, "tools/call", "graphql", "49");
        assert_eq!((paused("pulls/list"), shown()), (None, false), "o pedido que deu certo encerra a pausa");
        // Um limite que nenhuma consulta automática gasta não é anunciado como pausa delas.
        ask(UsageOrigin::Agent, "tools/call", "search", "0");
        assert!(paused("tools/call").is_some() && !shown());
    }

    #[test]
    fn a_hora_de_voltar_vem_do_servico_com_um_teto() {
        let now = Utc::now();
        let wait = |list: &[(&'static str, &str)]| (renews_at(Some(&names()), &headers(list), now) - now).num_seconds();
        assert_eq!((wait(&[("retry-after", "30")]), wait(&[]), wait(&[("retry-after", "999999")])), (30, 60, 3600));
        let millis = (now.timestamp_millis() + 90_000).to_string();
        assert!((88..=90).contains(&wait(&[("x-reset", &millis)])), "em milissegundos");
        assert_eq!(instant(u64::MAX / 2, now), None);
        assert_eq!(instant(40 * 86_400, now), None, "longe demais para ser a renovação");
    }

    /// O GraphQL do GitHub responde 200 com o limite esgotado, e o plugin conta como um erro qualquer.
    #[tokio::test]
    async fn sem_nada_sobrando_a_falha_do_pedido_e_o_limite() {
        let r = recorder();
        let empty = headers(&[("x-limit", "50"), ("x-left", "0")]);
        for reply in [Err(RpcError::new(1, "API rate limit exceeded")), Ok(Value::Null)] {
            let request = r.request("pulls/list");
            r.http().finish("a.com", UsageOutcome::Ok, 200);
            r.pace("a.com", UsageOutcome::Ok, Some(&names()), &empty);
            request.finish(&reply);
        }
        let asked: Vec<_> = rows(&r).into_iter().filter(|(k, _)| k.kind == Asked).map(|(k, _)| (k.outcome, k.code)).collect();
        assert!(asked.contains(&(UsageOutcome::RateLimited, -1)) && asked.contains(&(UsageOutcome::Ok, 0)), "o último que coube deu certo: {asked:?}");
    }

    #[tokio::test]
    async fn codigo_que_o_plugin_inventa_nao_cria_uma_linha_por_pedido() {
        let r = recorder();
        for code in 1000..1050 {
            r.request("x").finish(&Err(RpcError::new(code, "")));
        }
        let rows = rows(&r);
        assert_eq!((rows.len(), rows[0].0.code, rows[0].1.calls), (1, -1, 50));
    }

    #[test]
    fn o_status_diz_a_causa() {
        let none = HeaderMap::new();
        let of = |status, headers: &HeaderMap| of_status(status, Some(&names()), headers);
        assert_eq!([200, 304, 404, 401, 429, 403, 502].map(|s| of(s, &none)), [
            UsageOutcome::Ok, UsageOutcome::Ok, UsageOutcome::Rejected, UsageOutcome::Login, UsageOutcome::RateLimited, UsageOutcome::Forbidden, UsageOutcome::Service,
        ]);
        assert_eq!(of(403, &headers(&[("x-left", "0")])), UsageOutcome::RateLimited);
        assert_eq!(of(403, &headers(&[("retry-after", "60")])), UsageOutcome::RateLimited);
        assert_eq!(of(403, &headers(&[("x-left", "12")])), UsageOutcome::Forbidden);
    }

    #[test]
    fn le_o_limite_pelos_nomes_do_manifesto() {
        let now = Utc::now();
        let at = now.timestamp() + 600;
        let read = |list: &[(&'static str, &str)]| read_limit("a.com", &names(), &headers(list), now);
        let got = read(&[("x-limit", "5000"), ("x-left", "340.5"), ("x-reset", &at.to_string()), ("x-group", "core<b>")]).unwrap();
        assert_eq!((got.limit, got.remaining, got.resource.as_str(), got.reset_at.unwrap().timestamp()), (5000, 340, "coreb", at));
        assert_eq!(read(&[("x-limit", "10"), ("x-left", "3"), ("x-reset", "60")]).unwrap().reset_at, Some(now + chrono::Duration::seconds(60)));
        assert_eq!(read(&[("x-limit", "10"), ("x-left", "3"), ("x-group", "https://api.empresa.com/repos/x")]).unwrap().resource, "");
        assert_eq!(read(&[("x-limit", "10")]), None);
        assert_eq!(read(&[("x-limit", "0"), ("x-left", "x")]), None);
    }
}
