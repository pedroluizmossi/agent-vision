//! Configurações guardadas no daemon: limites, exportação/importação, favoritos, regras de etiqueta e contas do Claude.

use axum::extract::{Path, State};
use axum::response::Response;
use axum::routing::{get, post, put};
use axum::{Json, Router};

use super::{blocking, respond};
use crate::AppState;

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/limits", get(usage_limits))
        .route("/api/config/export", get(export_config))
        .route("/api/config/import", post(import_config))
        .route("/api/prompts/favorites", get(favorite_prompts).put(set_favorite_prompts))
        .route("/api/label-rules", get(label_rules).put(set_label_rules))
        .route("/api/blocked-models", get(blocked_models).put(set_blocked_models))
        .route("/api/model-levels", get(model_levels).put(save_model_levels))
        .route("/api/accounts/claude", get(claude_accounts).put(set_claude_accounts))
        .route("/api/accounts/claude/{account}/statusline", post(install_claude_statusline).delete(remove_claude_statusline))
        .route("/api/accounts/claude/{account}/cache-ttl", put(set_claude_cache_ttl))
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct CacheTtlBody {
    /// `5m`, `1h` ou `null` (o padrão do Claude Code, sem mexer).
    ttl: Option<av_core::CacheTtl>,
}

/// Escolhe o prazo do cache de prompt de uma conta do Claude Code (ADR 0028). Vale do próximo turno em diante.
async fn set_claude_cache_ttl(State(s): State<AppState>, Path(account): Path<String>, Json(body): Json<CacheTtlBody>) -> Response {
    respond(blocking(&s.manager, move |m| m.set_claude_cache_ttl(&account, body.ttl)).await)
}

/// Presets e modelos num JSON portátil (referências por nome e caminho).
async fn export_config(State(s): State<AppState>) -> Response {
    respond(av_core::bundle::export(&s.manager))
}

async fn import_config(State(s): State<AppState>, Json(bundle): Json<av_core::bundle::Bundle>) -> Response {
    respond(av_core::bundle::import(&s.manager, bundle))
}

/// Últimos limites de uso dos planos por assinatura, por agent.
async fn usage_limits(State(s): State<AppState>) -> Json<Vec<av_core::AgentLimits>> {
    Json(s.manager.usage_limits())
}

/// Modelos bloqueados: configuração do daemon, só do token mestre (sem linha em `scopes::ROUTES`).
async fn blocked_models(State(s): State<AppState>) -> Response {
    respond(s.manager.blocked_models())
}

async fn set_blocked_models(State(s): State<AppState>, Json(blocked): Json<av_core::BlockedModels>) -> Response {
    respond(s.manager.set_blocked_models(blocked))
}

/// Quem atende cada nível de modelo (ADR 0051): configuração do daemon, só do token mestre (sem linha em `scopes::ROUTES`).
async fn model_levels(State(s): State<AppState>) -> Response {
    respond(blocking(&s.manager, |m| m.model_levels()).await)
}

async fn save_model_levels(State(s): State<AppState>, Json(levels): Json<av_core::levels::ModelLevels>) -> Response {
    respond(blocking(&s.manager, move |m| m.save_model_levels(levels)).await)
}

async fn label_rules(State(s): State<AppState>) -> Response {
    respond(s.manager.label_rules())
}

async fn set_label_rules(State(s): State<AppState>, Json(list): Json<Vec<av_core::LabelRule>>) -> Response {
    respond(s.manager.set_label_rules(list))
}

async fn claude_accounts(State(s): State<AppState>) -> Response {
    respond(blocking(&s.manager, |m| Ok(m.claude_accounts())).await)
}

/// Troca as pastas das contas do Claude Code e relê as sessões em segundo plano.
async fn set_claude_accounts(State(s): State<AppState>, Json(input): Json<av_core::model::ClaudeAccountsSetting>) -> Response {
    let result = blocking(&s.manager, move |m| m.set_claude_accounts(input)).await;
    if result.is_ok() {
        let manager = s.manager.clone();
        tokio::spawn(async move {
            if let Err(e) = manager.scan_sessions().await {
                tracing::warn!("falha ao reler as sessões depois de trocar as contas: {e:#}");
            }
        });
    }
    respond(result)
}

/// Põe o repasse dos limites no statusline da conta (escreve no `settings.json` dela).
async fn install_claude_statusline(State(s): State<AppState>, Path(account): Path<String>) -> Response {
    respond(blocking(&s.manager, move |m| m.set_claude_statusline(&account, true)).await)
}

/// Volta o statusline da conta ao que era.
async fn remove_claude_statusline(State(s): State<AppState>, Path(account): Path<String>) -> Response {
    respond(blocking(&s.manager, move |m| m.set_claude_statusline(&account, false)).await)
}

async fn favorite_prompts(State(s): State<AppState>) -> Response {
    respond(s.manager.favorite_prompts())
}

async fn set_favorite_prompts(State(s): State<AppState>, Json(list): Json<Vec<String>>) -> Response {
    respond(s.manager.set_favorite_prompts(list))
}
