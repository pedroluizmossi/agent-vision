//! Benchmarks e preços de modelos, pelo provedor da capacidade `models` (ADR 0071).
//!
//! - **100% opt-in e sob demanda:** o daemon nunca consulta sozinho. Só quando o usuário dispara
//!   `POST /api/benchmarks/refresh`, que confere a chave e abre um job (`benchmarks.refresh`, decisão 0017);
//!   pedir de novo com a consulta rodando devolve o mesmo job.
//! - **Uma fonte por vez:** a escolhida ([`Choice`]) ou a primeira ligada. Preços de duas fontes não se misturam.
//! - **Credencial:** a chave de um oficial fica no chaveiro ([`av_official_plugins::Official::key`]). Nunca entra em log, banco,
//!   argv, CLI de agent ou resposta HTTP. A de um plugin de fora é a que o usuário deu ao domínio dele.
//! - **Cache local:** salvo na tabela `settings` sob [`av_core::benchmarks::CACHE_KEY`], alimentando
//!   tanto a UI (seletor de modelos e tela Uso) quanto a cascata de preços de [`Manager::model_price`].
//!   A validade (`AV_BENCHMARKS_TTL_HOURS`, padrão 24h) só indica se o cache está vencido (`stale`).
//! - **Teto de [`MAX_PAGES`] páginas.** O provedor devolve uma por pedido, com `next_cursor`.
//! - **Cache bom não é trocado por vazio:** uma resposta sem nenhum modelo aproveitável é erro.
//! - Só o token mestre alcança `/api/benchmarks*` (sem linha em `scopes.rs`).

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use av_core::Manager;
use av_core::benchmarks::{BenchmarkCache, CACHE_KEY, ModelBenchmark, read_models};
use av_core::integrations::ProviderId;
use av_core::providers::{Capability, ProviderInfo};
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post, put};
use axum::{Json, Router};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::AppState;
use crate::plugins::embedded;
use crate::plugins::host::Hosts;
use crate::vault::Vault;

const MAX_KEY_CHARS: usize = 4096;
const CHOICE_KEY: &str = "model_catalog_choice";
/// Validade padrão do cache local antes de marcar como desatualizado (`AV_BENCHMARKS_TTL_HOURS`).
pub(crate) const DEFAULT_TTL_HOURS: u64 = 24;
const MAX_PAGES: usize = 10;
/// `kind` do job da consulta.
const REFRESH_JOB: &str = "benchmarks.refresh";

/// A fonte que o usuário escolheu, quando há mais de uma.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Choice {
    #[serde(default)]
    provider: Option<ProviderId>,
}

/// Estado retornado pelas rotas `/api/benchmarks`.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct BenchmarkSnapshot {
    /// A fonte em uso; `None`: nenhum provedor ligado oferece benchmarks.
    provider: Option<ProviderId>,
    /// As fontes ligadas, para escolher.
    sources: Vec<ProviderId>,
    /// A fonte usa uma chave que se cola aqui.
    takes_key: bool,
    key_configured: bool,
    ttl_hours: u64,
    stale: bool,
    cache: Option<BenchmarkCache>,
}

pub(crate) struct Benchmarks {
    vault: Arc<Vault>,
    hosts: Arc<Hosts>,
    /// A pasta das chaves de antes do chaveiro.
    legacy: Option<PathBuf>,
    ttl_hours: u64,
}

impl Benchmarks {
    pub(crate) fn new(db: &Path, ttl_hours: u64, vault: Arc<Vault>, hosts: Arc<Hosts>) -> Self {
        Self { vault, hosts, legacy: crate::token::path_for(db).map(|p| p.with_file_name("secrets")), ttl_hours }
    }

    async fn has_key(&self, name: &'static str) -> bool {
        let vault = self.vault.clone();
        tokio::task::spawn_blocking(move || vault.host_key(name).ok().flatten().is_some()).await.unwrap_or(false)
    }

    fn register(&self, plugin: &str, name: &str, key: &str) -> anyhow::Result<()> {
        self.vault.set_host_key(name, key)?;
        anyhow::ensure!(self.vault.host_key(name)?.is_some_and(|s| s.expose() == key), "falha ao conferir a chave");
        self.hosts.logins.forget(plugin);
        if let Some(path) = self.legacy.as_ref().map(|dir| dir.join(format!("{plugin}.key")))
            && let Err(e) = std::fs::remove_file(path)
            && e.kind() != std::io::ErrorKind::NotFound
        {
            anyhow::bail!("chave salva, mas não foi possível remover o arquivo antigo");
        }
        Ok(())
    }

    /// O que muda o resultado da consulta na configuração da fonte.
    fn config_of(&self, source: &ProviderInfo) -> String {
        Value::Object(self.hosts.snapshot().config_in(&source.plugin, None)).to_string()
    }

    /// Vencido pela validade, de outra fonte ou buscado com outra configuração.
    fn is_stale(&self, source: Option<&ProviderInfo>, cache: Option<&BenchmarkCache>) -> bool {
        let Some(cache) = cache else { return false };
        if self.ttl_hours == 0 || source.is_some_and(|s| s.id != cache.provider || self.config_of(s) != cache.config) {
            return true;
        }
        Utc::now().signed_duration_since(cache.fetched_at) >= chrono::Duration::hours(self.ttl_hours as i64)
    }

    async fn snapshot(&self, manager: &Manager) -> Result<BenchmarkSnapshot, av_core::ManagerError> {
        let (choice, cache) = load_state(manager).await?;
        let sources = manager.providers().with(Capability::Models);
        let source = chosen(&sources, &choice);
        let key = source.and_then(key_of);
        Ok(BenchmarkSnapshot {
            provider: source.map(|s| s.id.clone()),
            sources: sources.iter().map(|s| s.id.clone()).collect(),
            takes_key: key.is_some(),
            key_configured: match key {
                Some(name) => self.has_key(name).await,
                None => source.is_some(),
            },
            ttl_hours: self.ttl_hours,
            stale: self.is_stale(source, cache.as_ref()),
            cache,
        })
    }

    /// Há uma chave, e os dados guardados venceram. Lê o chaveiro.
    pub(crate) async fn outdated(&self, manager: &Manager) -> bool {
        self.snapshot(manager).await.is_ok_and(|found| found.key_configured && found.stale)
    }

    /// Resumo leve para `GET /api/system`.
    pub(crate) async fn system_info(&self, manager: &Manager) -> Value {
        let Ok(found) = self.snapshot(manager).await else { return Value::Null };
        json!({
            "ttl_hours": found.ttl_hours,
            "provider": found.provider,
            "key_configured": found.key_configured,
            "cached_models": found.cache.as_ref().map_or(0, |c| c.models.len()),
            "fetched_at": found.cache.as_ref().map(|c| c.fetched_at),
            "stale": found.stale,
        })
    }
}

fn chosen<'a>(sources: &'a [ProviderInfo], choice: &Choice) -> Option<&'a ProviderInfo> {
    sources.iter().find(|s| Some(&s.id) == choice.provider.as_ref()).or(sources.first())
}

/// O nome da chave da fonte no chaveiro, se ela é um oficial que usa uma.
fn key_of(source: &ProviderInfo) -> Option<&'static str> {
    embedded::get(&source.plugin)?.official.key
}

/// O catálogo inteiro da fonte. `true`: parou no teto de páginas com mais por vir.
async fn fetch(manager: &Manager, source: &ProviderInfo) -> anyhow::Result<(Vec<ModelBenchmark>, bool)> {
    let (mut models, mut seen, mut cursor) = (Vec::new(), HashSet::new(), Value::Null);
    let mut truncated = false;
    for page in 1..=MAX_PAGES {
        let reply = manager.providers().call(&source.id, Capability::Models, "models/list", json!({ "cursor": cursor })).await?;
        for model in read_models(&reply) {
            // O `id` é o identificador estável; linhas de esforços diferentes podem repetir o slug.
            let key = model.id.clone().unwrap_or_else(|| format!("{}\n{}", model.slug, model.name));
            if seen.insert(key) {
                models.push(model);
            }
        }
        match reply["next_cursor"].as_str().filter(|next| !next.is_empty() && next.len() <= 512) {
            Some(next) => cursor = json!(next),
            None => break,
        }
        truncated = page == MAX_PAGES;
    }
    anyhow::ensure!(!models.is_empty(), "{} não devolveu nenhum modelo aproveitável; o cache anterior foi mantido", source.label);
    Ok((models, truncated))
}

async fn load_state(manager: &Manager) -> Result<(Choice, Option<BenchmarkCache>), av_core::ManagerError> {
    crate::routes::blocking(manager, |m| Ok((m.load_setting(CHOICE_KEY)?, m.load_setting(CACHE_KEY)?))).await
}

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/benchmarks", get(get_benchmarks))
        .route("/api/benchmarks/settings", put(save_settings))
        .route("/api/benchmarks/key", put(save_key).delete(delete_key))
        .route("/api/benchmarks/refresh", post(refresh))
        .route("/api/benchmarks/cache", delete(clear_cache))
}

async fn get_benchmarks(State(s): State<AppState>) -> Response {
    crate::routes::respond(s.benchmarks.snapshot(&s.manager).await)
}

async fn save_settings(State(s): State<AppState>, Json(choice): Json<Choice>) -> Response {
    if let Err(e) = crate::routes::blocking(&s.manager, move |m| m.save_setting(CHOICE_KEY, &choice)).await {
        return crate::routes::manager_error(e);
    }
    get_benchmarks(State(s)).await
}

/// A fonte em uso e o nome da chave dela.
async fn keyed(s: &AppState) -> Result<(String, &'static str), Box<Response>> {
    let (choice, _) = load_state(&s.manager).await.map_err(|e| Box::new(crate::routes::manager_error(e)))?;
    let sources = s.manager.providers().with(Capability::Models);
    let found = chosen(&sources, &choice).and_then(|source| Some((source.plugin.clone(), key_of(source)?)));
    found.ok_or_else(|| Box::new(crate::routes::error(StatusCode::BAD_REQUEST, "a fonte dos benchmarks não usa uma chave cadastrada aqui")))
}

#[derive(Deserialize)]
struct SaveKey {
    key: String,
}

async fn save_key(State(s): State<AppState>, body: axum::body::Bytes) -> Response {
    let Ok(input) = serde_json::from_slice::<SaveKey>(&body) else {
        return crate::routes::error(StatusCode::BAD_REQUEST, "chave inválida");
    };
    let key = input.key.trim().to_owned();
    if key.is_empty() || key.chars().count() > MAX_KEY_CHARS || key.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return crate::routes::error(StatusCode::BAD_REQUEST, "Cole uma chave de 1 a 4096 caracteres, sem espaços");
    }
    let (plugin, name) = match keyed(&s).await {
        Ok(found) => found,
        Err(response) => return *response,
    };
    let benchmarks = s.benchmarks.clone();
    match tokio::task::spawn_blocking(move || benchmarks.register(&plugin, name, &key)).await {
        Ok(Ok(())) => Json(json!({ "key_configured": true })).into_response(),
        Ok(Err(e)) => crate::routes::error(StatusCode::SERVICE_UNAVAILABLE, &e.to_string()),
        _ => crate::routes::error(StatusCode::INTERNAL_SERVER_ERROR, "Não foi possível gravar a chave"),
    }
}

async fn delete_key(State(s): State<AppState>) -> Response {
    let (plugin, name) = match keyed(&s).await {
        Ok(found) => found,
        Err(response) => return *response,
    };
    let benchmarks = s.benchmarks.clone();
    let gone = tokio::task::spawn_blocking(move || benchmarks.vault.delete_host_key(name)).await;
    s.benchmarks.hosts.logins.forget(&plugin);
    match gone {
        Ok(Ok(())) => StatusCode::NO_CONTENT.into_response(),
        _ => crate::routes::error(StatusCode::INTERNAL_SERVER_ERROR, "Não foi possível apagar a chave"),
    }
}

/// Confere a chave e abre o job da consulta. O resultado do job é o número de modelos; o app relê
/// `GET /api/benchmarks` quando ele termina.
async fn refresh(State(s): State<AppState>) -> Response {
    let (choice, _) = match load_state(&s.manager).await {
        Ok(state) => state,
        Err(e) => return crate::routes::manager_error(e),
    };
    let sources = s.manager.providers().with(Capability::Models);
    let Some(source) = chosen(&sources, &choice).cloned() else {
        return crate::routes::error(StatusCode::BAD_REQUEST, "nenhum plugin ligado oferece benchmarks: ligue um em Configurações → Integrações");
    };
    if let Some(name) = key_of(&source)
        && !s.benchmarks.has_key(name).await
    {
        return crate::routes::error(StatusCode::BAD_REQUEST, &format!("Cadastre a chave de {} em Configurações → Benchmarks", source.label));
    }
    let state = s.clone();
    crate::routes::jobs::accepted(s.manager.start_job(av_core::jobs::JobSpec::new(REFRESH_JOB, ""), move |_| async move {
        // A configuração de antes da consulta: se ela mudar no meio, o cache já nasce vencido.
        let config = state.benchmarks.config_of(&source);
        let (models, truncated) = fetch(&state.manager, &source).await.map_err(av_core::ManagerError::Internal)?;
        let count = models.len();
        let cache = BenchmarkCache { fetched_at: Utc::now(), provider: source.id, config, models, truncated };
        crate::routes::blocking(&state.manager, move |m| m.save_setting(CACHE_KEY, &cache)).await?;
        Ok(Some(json!({ "models": count })))
    }))
}

async fn clear_cache(State(s): State<AppState>) -> Response {
    let cleared = crate::routes::blocking(&s.manager, |m| m.save_setting(CACHE_KEY, &None::<BenchmarkCache>)).await;
    match cleared {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => crate::routes::manager_error(e),
    }
}
