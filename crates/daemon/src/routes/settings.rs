//! Configurações guardadas no daemon: limites, exportação/importação, favoritos, regras de etiqueta e contas do Claude.

use axum::extract::{Path, Query, State};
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
        .route("/api/run-defaults", get(run_defaults).put(set_run_defaults))
        .route("/api/run-choice", get(run_choice))
        .route("/api/compaction", get(compaction_settings))
        .route("/api/compaction/{agent}", put(set_compaction))
        .route("/api/agent-helpers", get(agent_helpers).put(set_agent_helpers))
        .route("/api/claude-code-mode", get(code_mode).put(set_code_mode))
        .route("/api/worktree-include", get(worktree_include).put(set_worktree_include))
        .route("/api/history-retention", get(history_retention).put(set_history_retention))
        .route("/api/history-retention/run", post(shorten_history))
        .route("/api/close-when-merged", get(close_when_merged).put(set_close_when_merged))
        .route("/api/build-cleanup", get(build_cleanup).put(set_build_cleanup))
        .route("/api/build-cleanup/run", post(clean_builds))
        .route("/api/accounts/claude", get(claude_accounts).put(set_claude_accounts))
        .route("/api/accounts/claude/{account}/statusline", post(install_claude_statusline).delete(remove_claude_statusline))
        .route("/api/accounts/claude/{account}/cache-ttl", put(set_claude_cache_ttl))
}

/// O limite de compactação de cada CLI e o que ela herda: só do token mestre (sem linha em `scopes::ROUTES`).
async fn compaction_settings(State(s): State<AppState>) -> Response {
    respond(blocking(&s.manager, |m| Ok(m.compaction_settings())).await)
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct CompactionBody {
    /// Tokens, ou `null` para herdar da CLI.
    tokens: Option<u64>,
}

async fn set_compaction(State(s): State<AppState>, Path(agent): Path<av_core::AgentKind>, Json(body): Json<CompactionBody>) -> Response {
    respond(blocking(&s.manager, move |m| m.set_compaction(agent, body.tokens)).await)
}

/// As ajudas ao agent (avisos, volta depois do limite, sugestões e fecho): só do token mestre (sem linha em `scopes::ROUTES`).
async fn agent_helpers(State(s): State<AppState>) -> Response {
    respond(blocking(&s.manager, |m| Ok(m.agent_helpers())).await)
}

async fn set_agent_helpers(State(s): State<AppState>, Json(patch): Json<av_core::manager::AgentHelpersPatch>) -> Response {
    respond(blocking(&s.manager, move |m| m.set_agent_helpers(patch)).await)
}

/// O Code Mode das sessões novas do Claude Code: só do token mestre (sem linha em `scopes::ROUTES`).
async fn code_mode(State(s): State<AppState>) -> Response {
    respond(blocking(&s.manager, |m| m.code_mode()).await)
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct CodeModeBody {
    enabled: bool,
}

async fn set_code_mode(State(s): State<AppState>, Json(body): Json<CodeModeBody>) -> Response {
    respond(blocking(&s.manager, move |m| m.set_code_mode(body.enabled)).await)
}

/// Se as worktrees novas recebem os arquivos do `.worktreeinclude`: só do token mestre (sem linha em `scopes::ROUTES`).
async fn worktree_include(State(s): State<AppState>) -> Response {
    respond(blocking(&s.manager, |m| m.worktree_include()).await)
}

async fn set_worktree_include(State(s): State<AppState>, Json(body): Json<av_core::model::WorktreeIncludeSetting>) -> Response {
    respond(blocking(&s.manager, move |m| m.set_worktree_include(body.enabled)).await)
}

/// Encurtar o detalhe das tarefas antigas (ADR 0120): só do token mestre (sem linha em `scopes::ROUTES`).
async fn history_retention(State(s): State<AppState>) -> Response {
    respond(blocking(&s.manager, |m| m.history_retention()).await)
}

async fn set_history_retention(State(s): State<AppState>, Json(body): Json<av_core::model::HistoryRetention>) -> Response {
    respond(blocking(&s.manager, move |m| m.set_history_retention(body)).await)
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct ShortenBody {
    days: u32,
    #[serde(default)]
    dry_run: bool,
}

async fn shorten_history(State(s): State<AppState>, Json(body): Json<ShortenBody>) -> Response {
    respond(blocking(&s.manager, move |m| m.shorten_history(body.days, body.dry_run)).await)
}

/// Encerrar a worktree quando o pull request é mesclado e limpar o build das paradas (ADR 0121): só do token mestre (sem linha em
/// `scopes::ROUTES`).
async fn close_when_merged(State(s): State<AppState>) -> Response {
    respond(blocking(&s.manager, |m| m.close_when_merged()).await)
}

async fn set_close_when_merged(State(s): State<AppState>, Json(body): Json<av_core::model::CloseWhenMerged>) -> Response {
    respond(blocking(&s.manager, move |m| m.set_close_when_merged(body.enabled)).await)
}

async fn build_cleanup(State(s): State<AppState>) -> Response {
    respond(blocking(&s.manager, |m| m.build_cleanup()).await)
}

async fn set_build_cleanup(State(s): State<AppState>, Json(body): Json<av_core::model::BuildCleanup>) -> Response {
    respond(blocking(&s.manager, move |m| m.set_build_cleanup(body)).await)
}

/// O mesmo corpo de encurtar o histórico: o prazo e se é só a contagem.
async fn clean_builds(State(s): State<AppState>, Json(body): Json<ShortenBody>) -> Response {
    respond(blocking(&s.manager, move |m| m.clean_builds(body.days, body.dry_run)).await)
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

/// Presets, projetos, bots e outras configurações num JSON portátil (referências por nome e caminho).
async fn export_config(State(s): State<AppState>) -> Response {
    respond(blocking(&s.manager, av_core::bundle::export).await)
}

async fn import_config(State(s): State<AppState>, Json(bundle): Json<av_core::bundle::Bundle>) -> Response {
    respond(blocking(&s.manager, move |m| av_core::bundle::import(m, bundle)).await)
}

/// Últimos limites de uso dos planos por assinatura, por agent.
async fn usage_limits(State(s): State<AppState>) -> Json<Vec<av_core::AgentLimits>> {
    Json(s.manager.usage_limits())
}

/// Modelos bloqueados: configuração do daemon, só do token mestre (sem linha em `scopes::ROUTES`).
async fn blocked_models(State(s): State<AppState>) -> Response {
    respond(blocking(&s.manager, |m| m.blocked_models()).await)
}

async fn set_blocked_models(State(s): State<AppState>, Json(blocked): Json<av_core::BlockedModels>) -> Response {
    respond(blocking(&s.manager, move |m| m.set_blocked_models(blocked)).await)
}

/// Quem atende cada nível de modelo (ADR 0051): configuração do daemon, só do token mestre (sem linha em `scopes::ROUTES`).
async fn model_levels(State(s): State<AppState>) -> Response {
    respond(blocking(&s.manager, |m| m.model_levels()).await)
}

async fn save_model_levels(State(s): State<AppState>, Json(levels): Json<av_core::levels::ModelLevels>) -> Response {
    respond(blocking(&s.manager, move |m| m.save_model_levels(levels)).await)
}

/// Os padrões de execução do usuário (ADR 0065): configuração do daemon, só do token mestre (sem linha em `scopes::ROUTES`).
async fn run_defaults(State(s): State<AppState>) -> Response {
    respond(blocking(&s.manager, |m| m.run_defaults()).await)
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct RunDefaultsBody {
    defaults: av_core::RunDefaults,
    /// Só grava se nada foi gravado ainda: os padrões que o app guardava antes de eles morarem aqui.
    #[serde(default)]
    only_if_unset: bool,
}

async fn set_run_defaults(State(s): State<AppState>, Json(body): Json<RunDefaultsBody>) -> Response {
    respond(blocking(&s.manager, move |m| m.set_run_defaults(body.defaults, body.only_if_unset)).await)
}

#[derive(serde::Deserialize)]
struct RunChoiceQuery {
    /// Pasta em que a tarefa rodaria: dela saem os padrões do projeto.
    cwd: Option<String>,
    preset_id: Option<uuid::Uuid>,
    agent: Option<av_core::AgentKind>,
    model: Option<String>,
    effort: Option<String>,
    account: Option<String>,
}

/// Com que CLI, conta, modelo e esforço uma tarefa enviada agora rodaria, e de onde sai cada um. Não cria nada.
async fn run_choice(State(s): State<AppState>, Query(q): Query<RunChoiceQuery>) -> Response {
    let request = av_core::RunRequest { agent: q.agent, model: q.model, effort: q.effort, account: q.account };
    respond(blocking(&s.manager, move |m| m.run_choice(q.cwd.as_deref(), q.preset_id, request)).await)
}

async fn label_rules(State(s): State<AppState>) -> Response {
    respond(blocking(&s.manager, |m| m.label_rules()).await)
}

async fn set_label_rules(State(s): State<AppState>, Json(list): Json<Vec<av_core::LabelRule>>) -> Response {
    respond(blocking(&s.manager, move |m| m.set_label_rules(list)).await)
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
    respond(blocking(&s.manager, |m| m.favorite_prompts()).await)
}

async fn set_favorite_prompts(State(s): State<AppState>, Json(list): Json<Vec<String>>) -> Response {
    respond(blocking(&s.manager, move |m| m.set_favorite_prompts(list)).await)
}
