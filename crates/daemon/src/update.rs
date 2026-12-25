//! `GET /api/update`, se saiu uma versão nova do agent-vision (ADR 0062), e `GET /api/update/releases`, as notas (ADR 0064). As regras do manifesto e da assinatura estão em
//! `av_core::update`; aqui fica a consulta.
//!
//! - **O daemon nunca consulta sozinho**: só quando o app pergunta, e o usuário desliga isso em Configurações. O pedido não leva
//!   nada da máquina nem do usuário. `AV_UPDATE_URL=0` desliga em toda parte.
//! - A resposta vale por [`FRESH`]; a falha, por [`RETRY`]. `?refresh=true` consulta de novo.
//! - As notas ficam só em memória, e a falha não apaga as que já vieram.
//! - Só avisa: quem baixa e instala é o app (`src-tauri`) e a CLI (`av update`).
//! - Só o token mestre (sem linha em `scopes.rs`).

use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Context, bail};
use av_core::update::{
    MAX_MANIFEST_BYTES, MAX_RELEASES_BYTES, Manifest, ReleaseList, ReleaseNotes, UpdateStatus, is_allowed_url, manifest_url, parse_releases, releases_url,
};
use axum::extract::{Query, State};
use axum::routing::get;
use axum::{Json, Router};
use serde::Deserialize;
use tokio::sync::Mutex;

use crate::AppState;

const FRESH: Duration = Duration::from_secs(6 * 3600);
const RETRY: Duration = Duration::from_secs(10 * 60);
const TIMEOUT: Duration = Duration::from_secs(15);

/// Cliente das consultas e dos downloads: só HTTPS, também nos redirecionamentos, menos com um endereço desta máquina.
pub fn client(url: &str) -> anyhow::Result<reqwest::Client> {
    if !is_allowed_url(url) {
        bail!("endereço recusado (só HTTPS): {url}");
    }
    Ok(reqwest::Client::builder().user_agent("agent-vision").connect_timeout(TIMEOUT).https_only(url.starts_with("https://")).build()?)
}

/// Baixa `url` até `max` bytes. `progress` recebe o que já veio e o total, se o servidor o disser.
pub async fn fetch(url: &str, max: usize, timeout: Duration, mut progress: impl FnMut(usize, Option<u64>)) -> anyhow::Result<Vec<u8>> {
    let mut reply = client(url)?.get(url).timeout(timeout).send().await?.error_for_status()?;
    let total = reply.content_length();
    if total.is_some_and(|total| total > max as u64) {
        bail!("a resposta passa de {} MB", max >> 20);
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = reply.chunk().await? {
        if bytes.len() + chunk.len() > max {
            bail!("a resposta passa de {} MB", max >> 20);
        }
        bytes.extend_from_slice(&chunk);
        progress(bytes.len(), total);
    }
    Ok(bytes)
}

/// O manifesto da versão mais recente.
pub async fn fetch_manifest(url: &str) -> anyhow::Result<Manifest> {
    let bytes = fetch(url, MAX_MANIFEST_BYTES, TIMEOUT, |_, _| {}).await.context("não deu para consultar a versão mais recente")?;
    Ok(Manifest::parse(&bytes)?)
}

async fn fetch_releases(url: &str) -> anyhow::Result<Vec<ReleaseNotes>> {
    let bytes = fetch(url, MAX_RELEASES_BYTES, TIMEOUT, |_, _| {}).await.context("não deu para ler as notas das versões")?;
    Ok(parse_releases(&bytes)?)
}

/// Se uma consulta feita em `at` ainda vale.
fn is_fresh(at: Instant, failed: bool) -> bool {
    at.elapsed() < if failed { RETRY } else { FRESH }
}

/// As últimas consultas.
pub(crate) struct Updates {
    url: Option<String>,
    releases_url: Option<String>,
    last: Mutex<Option<(Instant, UpdateStatus)>>,
    last_releases: Mutex<Option<(Instant, ReleaseList)>>,
}

impl Updates {
    pub(crate) fn from_env() -> Arc<Self> {
        Self::new(manifest_url(), releases_url())
    }

    fn new(url: Option<String>, releases_url: Option<String>) -> Arc<Self> {
        Arc::new(Self { url, releases_url, last: Mutex::new(None), last_releases: Mutex::new(None) })
    }

    async fn releases(&self, refresh: bool) -> ReleaseList {
        let Some(url) = &self.releases_url else { return ReleaseList { enabled: false, releases: vec![], error: None } };
        let mut last = self.last_releases.lock().await;
        if let Some((at, known)) = last.as_ref().filter(|_| !refresh)
            && is_fresh(*at, known.error.is_some())
        {
            return known.clone();
        }
        let list = match fetch_releases(url).await {
            Ok(releases) => ReleaseList { enabled: true, releases, error: None },
            Err(e) => {
                tracing::info!("consulta das notas: {e:#}");
                let releases = last.take().map(|(_, known)| known.releases).unwrap_or_default();
                ReleaseList { enabled: true, releases, error: Some(format!("{e:#}")) }
            }
        };
        *last = Some((Instant::now(), list.clone()));
        list
    }

    async fn status(&self, refresh: bool) -> UpdateStatus {
        let mut status = UpdateStatus {
            enabled: self.url.is_some(),
            current: env!("CARGO_PKG_VERSION").to_owned(),
            latest: None,
            available: false,
            notes_url: None,
            checked_at: None,
            error: None,
        };
        let Some(url) = &self.url else { return status };
        // A trava atravessa a consulta: várias janelas perguntando juntas fazem um pedido só.
        let mut last = self.last.lock().await;
        if let Some((at, known)) = last.as_ref().filter(|_| !refresh)
            && is_fresh(*at, known.error.is_some())
        {
            return known.clone();
        }
        status.checked_at = Some(chrono::Utc::now());
        match fetch_manifest(url).await {
            Ok(manifest) => {
                status.available = manifest.is_newer_than(&status.current);
                status.notes_url = Some(manifest.notes_url());
                status.latest = Some(manifest.version.to_string());
            }
            Err(e) => {
                tracing::info!("consulta de versão nova: {e:#}");
                status.error = Some(format!("{e:#}"));
            }
        }
        *last = Some((Instant::now(), status.clone()));
        status
    }
}

#[derive(Deserialize)]
struct UpdateQuery {
    #[serde(default)]
    refresh: bool,
}

async fn update(State(s): State<AppState>, Query(query): Query<UpdateQuery>) -> Json<UpdateStatus> {
    Json(s.updates.status(query.refresh).await)
}

async fn releases(State(s): State<AppState>, Query(query): Query<UpdateQuery>) -> Json<ReleaseList> {
    Json(s.updates.releases(query.refresh).await)
}

pub(crate) fn routes() -> Router<AppState> {
    Router::new().route("/api/update", get(update)).route("/api/update/releases", get(releases))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    async fn serve(body: &'static str) -> (String, Arc<AtomicUsize>) {
        let hits = Arc::new(AtomicUsize::new(0));
        let seen = hits.clone();
        let app = Router::new().route("/latest.json", get(move || {
            seen.fetch_add(1, Ordering::Relaxed);
            async move { body }
        }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/latest.json", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await });
        (url, hits)
    }

    #[tokio::test]
    async fn avisa_da_versao_nova_e_guarda_a_resposta() {
        let (url, hits) = serve(r#"{"version":"999.0.0","platforms":{}}"#).await;
        let updates = Updates::new(Some(url), None);
        let status = updates.status(false).await;
        assert_eq!((status.available, status.latest.as_deref()), (true, Some("999.0.0")));
        assert!(status.notes_url.unwrap().ends_with("v999.0.0") && status.error.is_none());
        updates.status(false).await;
        assert_eq!(hits.load(Ordering::Relaxed), 1);
        updates.status(true).await;
        assert_eq!(hits.load(Ordering::Relaxed), 2);
    }

    #[tokio::test]
    async fn falha_vira_motivo_e_desligado_nao_consulta() {
        let (url, _) = serve("não é json").await;
        let status = Updates::new(Some(url), None).status(false).await;
        assert!(status.enabled && !status.available && status.error.is_some());
        let status = Updates::new(Some("http://exemplo.com/latest.json".into()), None).status(false).await;
        assert!(status.error.unwrap().contains("HTTPS"));
        let off = Updates::new(None, None).status(true).await;
        assert!(!off.enabled && off.checked_at.is_none() && off.error.is_none());
    }

    #[tokio::test]
    async fn notas_ficam_na_memoria_e_a_falha_nao_apaga_as_lidas() {
        let hits = Arc::new(AtomicUsize::new(0));
        let seen = hits.clone();
        // A primeira consulta responde; as seguintes falham.
        let app = Router::new().route("/releases", get(move || {
            let first = seen.fetch_add(1, Ordering::Relaxed) == 0;
            async move { if first { r#"[{"tag_name":"v1.2.3","body":"novidade"}]"# } else { "limite de consultas" } }
        }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/releases", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await });
        let updates = Updates::new(None, Some(url));
        let list = updates.releases(false).await;
        assert_eq!((list.releases[0].version.as_str(), list.releases[0].notes.as_str(), &list.error), ("1.2.3", "novidade", &None));
        assert_eq!(updates.releases(false).await, list);
        assert_eq!(hits.load(Ordering::Relaxed), 1);
        let failed = updates.releases(true).await;
        assert!(failed.error.is_some() && failed.releases == list.releases);
        let off = Updates::new(None, None).releases(true).await;
        assert!(!off.enabled && off.releases.is_empty() && off.error.is_none());
    }

    #[tokio::test]
    async fn resposta_grande_demais_e_recusada() {
        let (url, _) = serve("0123456789").await;
        assert!(fetch(&url, 9, TIMEOUT, |_, _| {}).await.is_err());
        assert_eq!(fetch(&url, 10, TIMEOUT, |_, _| {}).await.unwrap().len(), 10);
    }
}
