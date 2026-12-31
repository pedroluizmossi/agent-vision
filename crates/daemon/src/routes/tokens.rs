//! Tokens com escopo da API (`/api/tokens`), para sistemas externos, e a lista dos escopos que existem
//! (`GET /api/scopes`). Só o token mestre alcança estas rotas (não há escopo para elas em
//! [`crate::scopes::ROUTES`]).
//!
//! O valor é `avt_` + 64 dígitos hexadecimais (o prefixo o distingue do token mestre) e aparece uma
//! única vez, na resposta da criação. O banco guarda só o SHA-256 dele; o `guard` calcula o hash do
//! que o pedido apresenta e procura a linha pelo índice único (comparar hashes não vaza o token por
//! tempo de resposta). `last_used_at` é gravado no máximo uma vez por minuto por token.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::json;
use sha2::Digest;
use tokio::sync::broadcast;
use uuid::Uuid;

use super::{ApiResult, blocking, error, respond};
use crate::AppState;
use crate::scopes::Caller;

/// Prefixo dos tokens com escopo.
pub(crate) const PREFIX: &str = "avt_";

/// Intervalo mínimo entre duas gravações de `last_used_at` do mesmo token.
const TOUCH_EVERY: Duration = Duration::from_secs(60);

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/tokens", get(list).post(create))
        .route("/api/tokens/{id}", delete(revoke))
        .route("/api/scopes", get(scopes))
}

/// Os escopos que existem (`scopes::ALL`), com a descrição: a fonte da lista do app (tokens e plugins).
async fn scopes() -> Response {
    let list: Vec<_> = crate::scopes::ALL.iter().map(|(name, description)| json!({ "name": name, "description": description })).collect();
    Json(list).into_response()
}

/// SHA-256 do token, em hexadecimal: o que o banco guarda.
pub(crate) fn hash(token: &str) -> String {
    use std::fmt::Write;
    // Desde o sha2 0.11 o digest não formata com `{:x}`: cada byte vira dois dígitos.
    let digest = sha2::Sha256::digest(token.as_bytes());
    let mut hex = String::with_capacity(digest.len() * 2);
    for byte in digest.iter() {
        let _ = write!(hex, "{byte:02x}");
    }
    hex
}

/// Quando cada token foi marcado como usado pela última vez, e o aviso de quem foi revogado (só em memória).
pub(crate) struct Uses {
    seen: Mutex<HashMap<Uuid, Instant>>,
    revoked: broadcast::Sender<Uuid>,
}

impl Default for Uses {
    fn default() -> Self {
        Self { seen: Mutex::default(), revoked: broadcast::channel(64).0 }
    }
}

impl Uses {
    /// Se já passou [`TOUCH_EVERY`] desde a última marca de `id` (e, se sim, anota agora).
    fn due(&self, id: Uuid) -> bool {
        let mut seen = self.seen.lock().unwrap_or_else(|p| p.into_inner());
        let now = Instant::now();
        match seen.get(&id) {
            Some(last) if now.duration_since(*last) < TOUCH_EVERY => false,
            _ => {
                seen.insert(id, now);
                true
            }
        }
    }

    /// Os tokens revogados daqui em diante, para as conexões abertas com eles fecharem.
    pub(crate) fn revocations(&self) -> broadcast::Receiver<Uuid> {
        self.revoked.subscribe()
    }

    /// O token foi revogado: já saiu do banco.
    fn revoke(&self, id: Uuid) {
        let _ = self.revoked.send(id);
        self.seen.lock().unwrap_or_else(|p| p.into_inner()).remove(&id);
    }
}

/// A identidade de um token com escopo apresentado no pedido, se ele existir no banco.
pub(crate) fn resolve(state: &AppState, token: &str) -> Option<Caller> {
    if !token.starts_with(PREFIX) {
        return None;
    }
    let found = match state.manager.api_token_by_hash(&hash(token)) {
        Ok(found) => found?,
        Err(e) => {
            tracing::warn!("falha ao procurar o token com escopo: {e}");
            return None;
        }
    };
    if state.api_token_uses.due(found.id) {
        let (manager, id) = (state.manager.clone(), found.id);
        tokio::task::spawn_blocking(move || {
            if let Err(e) = manager.touch_api_token(id, chrono::Utc::now()) {
                tracing::warn!("falha ao marcar o uso do token {id}: {e}");
            }
        });
    }
    Some(Caller::External { id: found.id, name: found.name, scopes: found.scopes })
}

async fn list(State(s): State<AppState>) -> Response {
    respond(blocking(&s.manager, |m| m.api_tokens()).await)
}

#[derive(Deserialize)]
struct CreateBody {
    name: String,
    scopes: Vec<String>,
}

async fn create(State(s): State<AppState>, Json(body): Json<CreateBody>) -> ApiResult {
    if let Some(unknown) = body.scopes.iter().find(|scope| !crate::scopes::is_known(scope)) {
        let known: Vec<&str> = crate::scopes::ALL.iter().map(|(name, _)| *name).collect();
        return Err(error(
            StatusCode::BAD_REQUEST,
            &format!("escopo desconhecido: {unknown} (conhecidos: {})", known.join(", ")),
        )
        .into());
    }
    let token = format!("{PREFIX}{}", av_core::secret::random_token());
    let digest = hash(&token);
    let created = blocking(&s.manager, move |m| m.create_api_token(&body.name, body.scopes, &digest)).await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({
            "id": created.id,
            "name": created.name,
            "scopes": created.scopes,
            "created_at": created.created_at,
            "token": token,
        })),
    )
        .into_response())
}

async fn revoke(State(s): State<AppState>, Path(id): Path<Uuid>) -> ApiResult {
    if !blocking(&s.manager, move |m| m.revoke_api_token(id)).await? {
        return Ok((
            StatusCode::NOT_FOUND,
            Json(json!({ "error": format!("token não encontrado: {id}"), "code": "token_not_found" })),
        )
            .into_response());
    }
    s.api_token_uses.revoke(id);
    Ok(StatusCode::NO_CONTENT.into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_e_sha256_em_hex() {
        assert_eq!(hash("abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }

    #[test]
    fn uso_marcado_no_maximo_uma_vez_por_minuto() {
        let uses = Uses::default();
        let id = Uuid::new_v4();
        assert!(uses.due(id));
        assert!(!uses.due(id));
        assert!(uses.due(Uuid::new_v4()));
        uses.revoke(id);
        assert!(uses.due(id));
    }
}
