//! Benchmarks de modelos via API v2 do Artificial Analysis.
//!
//! - **100% opt-in e sob demanda:** o daemon nunca consulta a API sozinho. Só faz chamadas quando o
//!   usuário dispara `POST /api/benchmarks/refresh`, que confere a chave e abre um job
//!   (`benchmarks.refresh`, decisão 0017); pedir de novo com a consulta rodando devolve o mesmo job.
//! - **Credencial:** entrada privativa do host no chaveiro. Nunca entra em
//!   log, banco, argv, CLI de agent ou resposta HTTP.
//! - **Cache local:** salvo na tabela `settings` sob [`av_core::benchmarks::CACHE_KEY`], alimentando
//!   tanto a UI (seletor de modelos e tela Uso) quanto a cascata de preços de [`Manager::model_price`].
//!   A validade (`AV_BENCHMARKS_TTL_HOURS`, padrão 24h) só indica se o cache está vencido (`stale`).
//! - **Proteção de cota e segurança:** teto de [`MAX_PAGES`] páginas (a API manda 200 modelos por
//!   página; só `page` é parâmetro), sem redirecionamentos, limite de [`MAX_PAGE_BYTES`] por página e
//!   timeout de 30s. A cota que a API informa (`X-RateLimit-*`) fica no cache para a UI mostrar.
//! - **Cache bom não é trocado por vazio:** uma resposta sem nenhum modelo aproveitável é erro.
//! - Só o token mestre alcança `/api/benchmarks*` (sem linha em `scopes.rs`).

use std::collections::HashSet;
use std::path::Path;
use std::time::Duration;

use av_core::Manager;
use av_core::benchmarks::{BenchmarkCache, BenchmarkQuota, BenchmarkTier, CACHE_KEY, ModelBenchmark, parse_api_page};
use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post, put};
use axum::{Router, http::HeaderValue};
use chrono::Utc;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::AppState;
use crate::vault::Vault;
use std::sync::Arc;
const MAX_KEY_CHARS: usize = 4096;
const BASE_URL: &str = "https://artificialanalysis.ai/api/v2";
const KEY_HOST: &str = "artificialanalysis.ai";
const KEY_FILE: &str = "artificial-analysis.key";
const SETTINGS_KEY: &str = "model_benchmarks_settings";
/// Validade padrão do cache local antes de marcar como desatualizado (`AV_BENCHMARKS_TTL_HOURS`).
pub(crate) const DEFAULT_TTL_HOURS: u64 = 24;
const MAX_PAGES: usize = 10;
const MAX_PAGE_BYTES: usize = 4 << 20;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);

/// Configuração salva do Artificial Analysis (`settings`, chave `model_benchmarks_settings`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct BenchmarkSettings {
    #[serde(default)]
    pub(crate) tier: BenchmarkTier,
}

/// De onde vem a chave ativa, sem expor o valor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum KeySource {
    Stored,
}

/// Estado retornado pelas rotas `/api/benchmarks`.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct BenchmarkSnapshot {
    pub(crate) settings: BenchmarkSettings,
    pub(crate) key_configured: bool,
    pub(crate) key_source: Option<KeySource>,
    pub(crate) ttl_hours: u64,
    pub(crate) stale: bool,
    pub(crate) cache: Option<BenchmarkCache>,
}

/// Estado dos benchmarks no daemon: cliente HTTP, chave salva e trava de atualização.
/// `kind` do job da consulta.
const REFRESH_JOB: &str = "benchmarks.refresh";

pub(crate) struct Benchmarks {
    client: Client,
    vault: Arc<Vault>,
    legacy: Option<std::path::PathBuf>,
    base_url: String,
    ttl_hours: u64,
}

impl Benchmarks {
    pub(crate) fn new(db: &Path, ttl_hours: u64) -> Self {
        Self::with_base_url(db, ttl_hours, BASE_URL)
    }

    pub(crate) fn with_base_url(db: &Path, ttl_hours: u64, base_url: impl Into<String>) -> Self {
        let client = Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(10))
            .timeout(REQUEST_TIMEOUT)
            .user_agent(format!("agent-vision/{}", env!("CARGO_PKG_VERSION")))
            .build()
            .expect("cliente HTTP dos benchmarks");
        Self {
            client,
            vault: Arc::new(Vault::system(db)),
            legacy: crate::token::path_for(db).map(|p| p.with_file_name("secrets").join(KEY_FILE)),
            base_url: base_url.into().trim_end_matches('/').to_owned(),
            ttl_hours,
        }
    }

    async fn resolve_key(&self) -> anyhow::Result<Option<(String, KeySource)>> {
        let vault = self.vault.clone();
        tokio::task::spawn_blocking(move || {
            Ok(vault.host_key(KEY_HOST)?.map(|key| (key.expose().to_owned(), KeySource::Stored)))
        }).await?
    }

    async fn key_source(&self) -> Option<KeySource> {
        self.resolve_key().await.ok().flatten().map(|(_, source)| source)
    }

    fn register(&self, key: &str) -> anyhow::Result<()> {
        self.vault.set_host_key(KEY_HOST, key)?;
        anyhow::ensure!(self.vault.host_key(KEY_HOST)?.is_some_and(|s| s.expose() == key), "falha ao conferir a chave");
        if let Some(path) = &self.legacy
            && let Err(e) = std::fs::remove_file(path)
            && e.kind() != std::io::ErrorKind::NotFound {
            anyhow::bail!("chave salva, mas não foi possível remover o arquivo antigo");
        }
        Ok(())
    }

    /// Vencido pela validade, ou buscado com outro plano que não o escolhido agora.
    fn is_stale(&self, tier: BenchmarkTier, cache: Option<&BenchmarkCache>) -> bool {
        let Some(cache) = cache else { return false };
        if self.ttl_hours == 0 || cache.tier != tier {
            return true;
        }
        let age = Utc::now().signed_duration_since(cache.fetched_at);
        age >= chrono::Duration::hours(self.ttl_hours as i64)
    }

    async fn snapshot(&self, settings: BenchmarkSettings, cache: Option<BenchmarkCache>) -> BenchmarkSnapshot {
        let key_source = self.key_source().await;
        let stale = self.is_stale(settings.tier, cache.as_ref());
        BenchmarkSnapshot {
            settings,
            key_configured: key_source.is_some(),
            key_source,
            ttl_hours: self.ttl_hours,
            stale,
            cache,
        }
    }

    /// Resumo leve para `GET /api/system`.
    pub(crate) async fn system_info(&self, manager: &Manager) -> Value {
        let (settings, cache) = load_state(manager).await.unwrap_or_default();
        let source = self.key_source().await;
        json!({
            "ttl_hours": self.ttl_hours,
            "tier": settings.tier,
            "key_configured": source.is_some(),
            "key_source": source,
            "cached_models": cache.as_ref().map_or(0, |c| c.models.len()),
            "fetched_at": cache.as_ref().map(|c| c.fetched_at),
            "stale": self.is_stale(settings.tier, cache.as_ref()),
        })
    }

    async fn fetch_catalog(&self, tier: BenchmarkTier, api_key: &str) -> anyhow::Result<Catalog> {
        let header = HeaderValue::from_str(api_key).map_err(|_| anyhow::anyhow!("chave de API contém caracteres inválidos"))?;
        let mut catalog = Catalog::default();
        let mut seen = HashSet::new();

        for page in 1..=MAX_PAGES {
            let url = format!("{}{}?page={page}", self.base_url, tier.path());
            let mut response = self
                .client
                .get(&url)
                .header("x-api-key", header.clone())
                .send()
                .await
                .map_err(|e| anyhow::anyhow!("não foi possível conectar ao Artificial Analysis: {e}"))?;

            let status = response.status();
            let quota = quota_of(response.headers());
            if status == reqwest::StatusCode::FORBIDDEN && tier == BenchmarkTier::Pro {
                anyhow::bail!("esta chave não alcança o plano Pro do Artificial Analysis (HTTP 403); escolha o plano Free ou use uma chave Pro");
            }
            if status == reqwest::StatusCode::UNAUTHORIZED || status == reqwest::StatusCode::FORBIDDEN {
                anyhow::bail!("chave recusada pelo Artificial Analysis (HTTP {status}); verifique a chave ou o plano selecionado");
            }
            if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
                let wait = response
                    .headers()
                    .get("retry-after")
                    .and_then(|v| v.to_str().ok())
                    .and_then(|v| v.trim().parse::<u64>().ok())
                    .map(|secs| format!("em cerca de {} min", secs.div_ceil(60).max(1)))
                    .unwrap_or_else(|| "mais tarde".into());
                anyhow::bail!("limite diário da API do Artificial Analysis atingido (HTTP 429); tente novamente {wait}");
            }
            anyhow::ensure!(status.is_success(), "o Artificial Analysis respondeu HTTP {status}");
            catalog.quota = quota.or(catalog.quota);

            let body = crate::mcp_client::read_body(&mut response, MAX_PAGE_BYTES).await.map_err(|e| match e {
                crate::mcp_client::BodyError::TooLarge => anyhow::anyhow!("a resposta da API passou de {} MB", MAX_PAGE_BYTES >> 20),
                e => e.into(),
            })?;

            let payload: Value = serde_json::from_slice(&body)
                .map_err(|e| anyhow::anyhow!("resposta JSON inválida do Artificial Analysis: {e}"))?;
            let parsed = parse_api_page(&payload)?;
            for model in parsed.models {
                // O `id` é o identificador estável; linhas de esforços diferentes podem repetir o slug.
                let key = model.id.clone().unwrap_or_else(|| format!("{}\n{}", model.slug, model.name));
                if seen.insert(key) {
                    catalog.models.push(model);
                }
            }
            if !parsed.has_more {
                break;
            }
            catalog.truncated = page == MAX_PAGES;
        }
        anyhow::ensure!(
            !catalog.models.is_empty(),
            "o Artificial Analysis não devolveu nenhum modelo aproveitável; o cache anterior foi mantido"
        );
        Ok(catalog)
    }
}

/// O que uma consulta completa ao catálogo trouxe.
#[derive(Debug, Default)]
struct Catalog {
    models: Vec<ModelBenchmark>,
    truncated: bool,
    quota: Option<BenchmarkQuota>,
}

/// A cota nos cabeçalhos `X-RateLimit-*` (o `Reset` é um horário Unix em segundos).
fn quota_of(headers: &axum::http::HeaderMap) -> Option<BenchmarkQuota> {
    let number = |name: &str| headers.get(name)?.to_str().ok()?.trim().parse::<i64>().ok();
    Some(BenchmarkQuota {
        limit: u32::try_from(number("x-ratelimit-limit")?).ok()?,
        remaining: u32::try_from(number("x-ratelimit-remaining")?).ok()?,
        reset_at: number("x-ratelimit-reset").and_then(|secs| chrono::DateTime::from_timestamp(secs, 0)),
    })
}

async fn load_state(manager: &Manager) -> Result<(BenchmarkSettings, Option<BenchmarkCache>), av_core::ManagerError> {
    crate::routes::blocking(manager, |m| {
        let settings: BenchmarkSettings = m.load_setting(SETTINGS_KEY)?;
        let cache: Option<BenchmarkCache> = m.load_setting(CACHE_KEY)?;
        Ok((settings, cache))
    })
    .await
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
    match load_state(&s.manager).await {
        Ok((settings, cache)) => Json(s.benchmarks.snapshot(settings, cache).await).into_response(),
        Err(e) => crate::routes::manager_error(e),
    }
}

async fn save_settings(State(s): State<AppState>, Json(settings): Json<BenchmarkSettings>) -> Response {
    let saved = crate::routes::blocking(&s.manager, move |m| {
        m.save_setting(SETTINGS_KEY, &settings)?;
        let cache: Option<BenchmarkCache> = m.load_setting(CACHE_KEY)?;
        Ok((settings, cache))
    })
    .await;
    match saved {
        Ok((settings, cache)) => Json(s.benchmarks.snapshot(settings, cache).await).into_response(),
        Err(e) => crate::routes::manager_error(e),
    }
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
    let benchmarks = s.benchmarks.clone();
    match tokio::task::spawn_blocking(move || benchmarks.register(&key)).await {
        Ok(Ok(())) => Json(json!({ "key_configured": true, "key_source": KeySource::Stored })).into_response(),
        Ok(Err(e)) => crate::routes::error(StatusCode::SERVICE_UNAVAILABLE, &e.to_string()),
        _ => crate::routes::error(StatusCode::INTERNAL_SERVER_ERROR, "Não foi possível gravar a chave"),
    }
}

async fn delete_key(State(s): State<AppState>) -> Response {
    let benchmarks = s.benchmarks.clone();
    match tokio::task::spawn_blocking(move || benchmarks.vault.delete_host_key(KEY_HOST)).await {
        Ok(Ok(())) => StatusCode::NO_CONTENT.into_response(),
        _ => crate::routes::error(StatusCode::INTERNAL_SERVER_ERROR, "Não foi possível apagar a chave"),
    }
}

/// Confere a chave e abre o job da consulta. O resultado do job é o número de modelos; o app relê
/// `GET /api/benchmarks` quando ele termina.
async fn refresh(State(s): State<AppState>) -> Response {
    let api_key = match s.benchmarks.resolve_key().await {
        Ok(Some((key, _))) => key,
        Ok(None) => {
            return crate::routes::error(
                StatusCode::BAD_REQUEST,
                "Recadastre a chave do Artificial Analysis em Configurações → Benchmarks",
            );
        }
        Err(e) => return crate::routes::error(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
    };
    let state = s.clone();
    crate::routes::jobs::accepted(s.manager.start_job(av_core::jobs::JobSpec::new(REFRESH_JOB, ""), move |_| async move {
        let (settings, _) = load_state(&state.manager).await?;
        let catalog = state.benchmarks.fetch_catalog(settings.tier, &api_key).await.map_err(av_core::ManagerError::Internal)?;
        let cache = BenchmarkCache {
            fetched_at: Utc::now(),
            tier: settings.tier,
            models: catalog.models,
            truncated: catalog.truncated,
            quota: catalog.quota,
        };
        let models = cache.models.len();
        crate::routes::blocking(&state.manager, move |m| m.save_setting(CACHE_KEY, &cache)).await?;
        Ok(Some(serde_json::json!({ "models": models })))
    }))
}

async fn clear_cache(State(s): State<AppState>) -> Response {
    let cleared = crate::routes::blocking(&s.manager, |m| m.save_setting(CACHE_KEY, &None::<BenchmarkCache>)).await;
    match cleared {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => crate::routes::manager_error(e),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use axum::extract::Query;
    use axum::http::HeaderMap;

    use super::*;

    #[derive(Deserialize)]
    struct PageQuery {
        page: Option<usize>,
        page_size: Option<usize>,
    }

    async fn mock_aa_server() -> (String, Arc<AtomicUsize>) {
        let calls = Arc::new(AtomicUsize::new(0));
        let counter = calls.clone();
        let app = Router::new().route(
            "/language/models/free",
            get(move |headers: HeaderMap, Query(q): Query<PageQuery>| {
                let counter = counter.clone();
                async move {
                    counter.fetch_add(1, Ordering::SeqCst);
                    if headers.get("x-api-key").and_then(|v| v.to_str().ok()) != Some("aa_secret_test") {
                        return (StatusCode::UNAUTHORIZED, Json(json!({ "error": "invalid key" }))).into_response();
                    }
                    // Só `page` é parâmetro da API.
                    if q.page_size.is_some() {
                        return (StatusCode::BAD_REQUEST, Json(json!({ "error": "unknown parameter" }))).into_response();
                    }
                    let quota = [("x-ratelimit-limit", "100"), ("x-ratelimit-remaining", "97"), ("x-ratelimit-reset", "1800000000")];
                    match q.page.unwrap_or(1) {
                        1 => (quota, Json(json!({
                            "pagination": { "page": 1, "total_pages": 2, "has_more": true },
                            "data": [{
                                "slug": "gpt-7-nova",
                                "name": "GPT-7 Nova",
                                "model_creator": { "name": "OpenAI" },
                                "id": "id-nova-high",
                                "evaluations": {
                                    "artificial_analysis_intelligence_index": 72.5,
                                    "artificial_analysis_coding_index": null,
                                    "artificial_analysis_engineering_index": 70.1
                                },
                                "pricing": {
                                    "price_1m_input_tokens": 3.5,
                                    "price_1m_output_tokens": 14.0,
                                    "price_1m_cache_hit_tokens": 0.35
                                },
                                "performance_v3": {
                                    "mean_output_tokens_per_second": 142.0,
                                    "mean_time_to_first_token_seconds": 0.65
                                }
                            }, {
                                // Outro esforço do mesmo modelo: slug igual, `id` diferente.
                                "id": "id-nova-low",
                                "slug": "gpt-7-nova",
                                "name": "GPT-7 Nova (low)",
                                "evaluations": { "artificial_analysis_intelligence_index": 60.0 }
                            }]
                        }))).into_response(),
                        _ => Json(json!({
                            "pagination": { "page": 2, "total_pages": 2, "has_more": false },
                            "data": [{
                                "slug": "claude-sonnet-6",
                                "name": "Claude Sonnet 6",
                                "model_creator": { "name": "Anthropic" },
                                "evaluations": {
                                    "artificial_analysis_intelligence_index": 74.2
                                },
                                "pricing": {
                                    "price_1m_input_tokens": 2.5,
                                    "price_1m_output_tokens": 12.5
                                }
                            }]
                        })).into_response(),
                    }
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        (format!("http://{addr}"), calls)
    }

    #[tokio::test]
    async fn cofre_exige_recadastro_e_so_entao_remove_arquivo_antigo() {
        let temp = tempfile::tempdir().unwrap();
        let bench = Benchmarks::new(&temp.path().join("dados.db"), 24);
        let path = bench.legacy.as_ref().unwrap();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, "conteúdo legado inválido").unwrap();
        assert!(bench.resolve_key().await.unwrap().is_none());
        assert!(path.exists());
        bench.register("nova").unwrap();
        assert!(!path.exists());
        assert_eq!(bench.resolve_key().await.unwrap().unwrap().0, "nova");
        assert!(bench.vault.get(KEY_HOST).is_err());
    }

    #[tokio::test]
    async fn busca_paginada_salva_cache_e_alimenta_model_price() {
        let (base_url, calls) = mock_aa_server().await;
        let manager = Manager::new(av_core::Store::in_memory().unwrap()).unwrap();
        let benchmarks = Benchmarks::with_base_url(Path::new(""), 24, &base_url);

        // Sem chave, recusa antes de chamar a rede.
        assert!(benchmarks.resolve_key().await.unwrap().is_none());

        benchmarks.register("aa_secret_test").unwrap();
        let (key, source) = benchmarks.resolve_key().await.unwrap().unwrap();
        assert_eq!(source, KeySource::Stored);

        let catalog = benchmarks.fetch_catalog(BenchmarkTier::Free, &key).await.unwrap();
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        assert!(!catalog.truncated);
        let quota = catalog.quota;
        let seen = quota.unwrap();
        assert_eq!((seen.limit, seen.remaining), (100, 97));
        assert_eq!(seen.reset_at.unwrap().timestamp(), 1_800_000_000);
        let models = catalog.models;
        // As duas linhas do mesmo slug ficam: o `id` é que identifica.
        assert_eq!(models.iter().map(|m| m.slug.as_str()).collect::<Vec<_>>(), ["gpt-7-nova", "gpt-7-nova", "claude-sonnet-6"]);

        // Grava o cache no banco e confere que `Manager::model_price` encontra um modelo fora da tabela embutida.
        let cache = BenchmarkCache { fetched_at: Utc::now(), tier: BenchmarkTier::Free, models, truncated: false, quota };
        assert!(benchmarks.is_stale(BenchmarkTier::Pro, Some(&cache)), "cache de outro plano conta como vencido");
        assert!(!benchmarks.is_stale(BenchmarkTier::Free, Some(&cache)));
        manager.save_setting(CACHE_KEY, &cache).unwrap();

        let price = manager.model_price(av_core::AgentKind::Codex, "gpt-7-nova").await.unwrap();
        assert_eq!(price.input, 3.5);
        assert_eq!(price.output, 14.0);
        assert_eq!(price.cached, Some(0.35));

        // Chave inválida devolve erro claro.
        let err = benchmarks.fetch_catalog(BenchmarkTier::Free, "chave_errada").await.unwrap_err().to_string();
        assert!(err.contains("recusada"), "erro inesperado: {err}");
    }
}
