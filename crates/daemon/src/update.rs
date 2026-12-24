//! `GET /api/update`: se saiu uma versão nova do agent-vision (ADR 0062). As regras do manifesto e da assinatura estão em
//! `av_core::update`; aqui fica a consulta.
//!
//! - **O daemon nunca consulta sozinho**: só quando o app pergunta, e o usuário desliga isso em Configurações. O pedido não leva
//!   nada da máquina nem do usuário. `AV_UPDATE_URL=0` desliga em toda parte.
//! - A resposta vale por [`FRESH`]; a falha, por [`RETRY`]. `?refresh=true` consulta de novo.
//! - Só avisa: quem baixa e instala é o app (`src-tauri`) e a CLI (`av update`).
//! - Só o token mestre (sem linha em `scopes.rs`).

use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Context, bail};
use av_core::update::{MAX_MANIFEST_BYTES, Manifest, UpdateStatus, is_allowed_url, manifest_url};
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

/// A última consulta.
pub(crate) struct Updates {
    url: Option<String>,
    last: Mutex<Option<(Instant, UpdateStatus)>>,
}

impl Updates {
    pub(crate) fn from_env() -> Arc<Self> {
        Self::new(manifest_url())
    }

    fn new(url: Option<String>) -> Arc<Self> {
        Arc::new(Self { url, last: Mutex::new(None) })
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
            && at.elapsed() < if known.error.is_some() { RETRY } else { FRESH }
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

pub(crate) fn routes() -> Router<AppState> {
    Router::new().route("/api/update", get(update))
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
        let updates = Updates::new(Some(url));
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
        let status = Updates::new(Some(url)).status(false).await;
        assert!(status.enabled && !status.available && status.error.is_some());
        let status = Updates::new(Some("http://exemplo.com/latest.json".into())).status(false).await;
        assert!(status.error.unwrap().contains("HTTPS"));
        let off = Updates::new(None).status(true).await;
        assert!(!off.enabled && off.checked_at.is_none() && off.error.is_none());
    }

    #[tokio::test]
    async fn resposta_grande_demais_e_recusada() {
        let (url, _) = serve("0123456789").await;
        assert!(fetch(&url, 9, TIMEOUT, |_, _| {}).await.is_err());
        assert_eq!(fetch(&url, 10, TIMEOUT, |_, _| {}).await.unwrap().len(), 10);
    }
}
