//! Saúde do daemon, o pedido para ele parar (`av daemon stop`), informações do sistema, consumo de memória e CPU (`crate::usage`) e as CLIs dos
//! agents (versão, modelos e login).

use av_core::AgentKind;
use axum::extract::{Extension, Path, Query, State};
use axum::response::{IntoResponse, Response};
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::json;

use super::{ApiResult, error, off_runtime, respond};
use crate::AppState;
use crate::scopes::Caller;

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/health", get(health))
        .route("/api/shutdown", post(shutdown))
        .route("/api/system", get(system))
        .route("/api/system/tools", get(system_tools))
        .route("/api/usage", get(usage))
        .route("/api/agents", get(agents))
        .route("/api/agents/{kind}/models", get(agent_models))
        .route("/api/agents/{kind}/version", get(agent_version))
        .route("/api/agents/{kind}/login", get(agent_login))
}

/// Barato o bastante para a CLI usar como "o daemon está no ar?" e para a aba Sistema reler.
/// É a única rota sem credencial; sem o token mestre (também com um token com escopo) só diz que está
/// no ar e a versão.
async fn health(State(s): State<AppState>, caller: Option<Extension<Caller>>) -> Json<serde_json::Value> {
    if !caller.is_some_and(|Extension(c)| c.is_master()) {
        return Json(json!({ "ok": true, "version": env!("CARGO_PKG_VERSION") }));
    }
    let manager = s.manager.clone();
    let health = off_runtime(move || manager.health()).await.ok();
    Json(json!({
        "ok": true,
        "version": env!("CARGO_PKG_VERSION"),
        "native_integrations": cfg!(windows),
        "uptime_secs": (chrono::Utc::now() - s.system.started_at).num_seconds().max(0),
        "tasks": health.as_ref().map(|h| json!({ "running": h.running, "queued": h.queued, "processes": h.processes })),
        "subscribers": health.as_ref().map(|h| h.subscribers),
        "bus_lagged": health.as_ref().map(|h| h.bus_lagged),
        "db_bytes": health.as_ref().and_then(|h| h.db_bytes),
        // Linhas de log das CLIs que nenhum parser reconheceu: formato novo, uso subcontado.
        "unknown_lines": health.as_ref().map(|h| h.formats.iter().map(|f| f.unknown_lines).sum::<u64>()),
        "formats": health.as_ref().map(|h| &h.formats),
        "terminals": s.terminals.list().len(),
        "services": s.services.running(),
    }))
}

/// Desliga o daemon pelo mesmo caminho do `SIGTERM`: para serviços, plugins e as CLIs das tarefas e
/// depois fecha as conexões. Responde antes de desligar; quem pediu confere pelo `/api/health`. Só o
/// token mestre (fica fora de `scopes::ROUTES`). O daemon que tem dono (o embutido no app, o
/// `--exit-on-eof`) recusa: ele termina quando o dono fecha.
async fn shutdown(State(s): State<AppState>) -> Response {
    match &s.api_stop {
        Some(stop) => {
            stop.notify_one();
            (StatusCode::ACCEPTED, Json(json!({ "ok": true }))).into_response()
        }
        None => error(StatusCode::CONFLICT, "este daemon é do app e termina quando o app fecha"),
    }
}

/// Memória e CPU do daemon e dos serviços com processo. Mede na hora (com cache curto), fora das
/// threads do runtime; os grupos vêm só do estado dos serviços.
async fn usage(State(s): State<AppState>) -> ApiResult {
    let (usage, processes) = (s.usage.clone(), s.services.processes());
    Ok(Json(off_runtime(move || usage.report(processes)).await?).into_response())
}

/// Confere as ferramentas externas de verdade: `gh` e `az` (versão e login) e o editor.
async fn system_tools(State(s): State<AppState>) -> Json<serde_json::Value> {
    let integrations = s.integrations.check().await;
    let editor = s.system.editor.first().cloned().unwrap_or_default();
    let editor_path = which::which(&editor).ok().map(|p| p.display().to_string());
    Json(json!({
        "integrations": integrations,
        "editor": { "command": s.system.editor.join(" "), "path": editor_path },
    }))
}

/// Como este daemon está rodando: processo, armazenamento e orquestração. Só leitura.
async fn system(State(s): State<AppState>) -> Json<serde_json::Value> {
    // O teste real do sandbox roda uma vez (o hospedeiro já o faz ao subir); depois é só o resultado.
    let sandbox = match tokio::task::spawn_blocking(s.plugin_hosts.availability_fn()).await {
        Ok(crate::sandbox::Availability::Ready { tool, version }) => {
            json!({ "available": true, "tool": tool.display().to_string(), "version": version })
        }
        Ok(crate::sandbox::Availability::Unavailable { reason }) => json!({ "available": false, "reason": reason }),
        Err(e) => json!({ "available": false, "reason": format!("não deu para conferir o sandbox: {e}") }),
    };
    Json(json!({
        "version": env!("CARGO_PKG_VERSION"),
        "addr": s.system.addr.to_string(),
        "pid": std::process::id(),
        // `av` quando sobe por `av daemon`; o binário do app quando é o daemon embutido.
        "executable": std::env::current_exe().ok().map(|p| p.display().to_string()),
        "started_at": s.system.started_at.to_rfc3339(),
        "db_path": s.system.db_path.display().to_string(),
        "worktrees": s.manager.worktrees_dir().display().to_string(),
        "mcp_url": s.manager.orchestration_url(),
        "limits": s.manager.limits(),
        // As suítes fixas que conferem as entregas (`check` do projeto e do plano), com o comando por extenso.
        "check_suites": s.manager.check_suites().into_iter()
            .map(|(value, label)| json!({ "value": value, "label": label })).collect::<Vec<_>>(),
        "editor": s.system.editor.join(" "),
        "session_scan_secs": s.system.session_scan_secs,
        "session_watch_secs": s.system.session_watch_secs,
        "work_watch_secs": s.work_watch.status().interval_secs,
        // Vigia do bot de documentação (`AV_DOCBOT_WATCH_SECS`): relê os PRs acompanhados pelo `gh`.
        "docbot_watch_secs": s.system.docbot_watch_secs,
        "task_pr_watch_secs": s.system.task_pr_watch_secs,
        // Relógio dos agendamentos (`AV_SCHEDULES`): desligado, nada roda sozinho na hora marcada.
        "schedules_enabled": s.system.schedules,
        "live_narration": s.narrator.system_settings(&s.manager).await,
        "journal": s.summarizer.system_settings(&s.manager).await,
        "benchmarks": s.benchmarks.system_info(&s.manager).await,
        // Shell dos terminais soltos e dos comandos dos serviços (`AV_SHELL`) e a sintaxe dele.
        "shell": av_core::shell::Shell::current().program.display().to_string(),
        "shell_kind": av_core::shell::Shell::current().kind,
        "service_stop_secs": s.system.service_stop_secs,
        "service_health_secs": s.system.service_health_secs,
        "task_services_max": s.system.task_services_max,
        // Conexões (decisão 0013): validade da credencial por comando e ociosidade dos servidores stdio.
        "credential_ttl_secs": s.system.credential_ttl_secs,
        "stdio_idle_secs": s.system.stdio_idle_secs,
        "tool_output_chars": av_core::adapters::tool_output_chars(),
        // O Claude Code recebe as ferramentas de plano (`AV_CLAUDE_PLAN_TOOLS`), de onde sai o plano à vista.
        "claude_plan_tools": av_core::adapters::claude_plan_tools(),
        "skills_dir": s.manager.skills_dir().display().to_string(),
        // Pastas extras de JDKs das sugestões de serviço (`AV_JDK_DIRS`), além dos lugares conhecidos.
        "jdk_dirs": av_core::service_profiles::jdk::configured_dirs()
            .iter()
            .map(|p| p.display().to_string())
            .collect::<Vec<_>>(),
        // Pasta dos plugins (`AV_PLUGINS_DIR` ou `plugins` ao lado do banco).
        "plugins_dir": s.plugins.dir().map(|p| p.display().to_string()),
        // Sandbox dos plugins: a ferramenta e a versão, ou por que está indisponível (plugins bloqueados).
        "plugin_sandbox": sandbox,
        // A CLI do ai-memory pedida em `AV_AI_MEMORY_BIN`; vazio: o `ai-memory` do PATH.
        "native_integrations": cfg!(windows),
        "ai_memory_bin": crate::ai_memory::configured_bin(),
        // O bubblewrap pedido em `AV_BWRAP_BIN` (Linux); vazio: o `bwrap` do PATH.
        "bwrap_bin": std::env::var("AV_BWRAP_BIN").ok().filter(|v| !v.trim().is_empty()),
        "claude_homes": s.manager.claude_homes(),
        "limits_dir": s.manager.limits_dir().map(|p| p.display().to_string()),
        "spent_last_day": s.manager.spent_last_day().ok(),
        "formats": s.manager.formats(),
    }))
}

async fn agents(State(s): State<AppState>) -> impl IntoResponse {
    Json(s.manager.agents())
}

#[derive(Deserialize)]
struct ModelsQuery {
    /// Ignora o cache e consulta a CLI de novo.
    #[serde(default)]
    refresh: bool,
    /// Só o que já está em cache, sem abrir a CLI (vazio se nada foi consultado).
    #[serde(default)]
    cached: bool,
}

#[derive(Deserialize)]
struct VersionQuery {
    #[serde(default)]
    refresh: bool,
}

async fn agent_version(
    State(s): State<AppState>,
    Path(kind): Path<AgentKind>,
    Query(q): Query<VersionQuery>,
) -> ApiResult<Json<serde_json::Value>> {
    let version = s.manager.agent_version(kind, q.refresh).await?;
    Ok(Json(json!({ "version": version })))
}

/// Login da CLI pelo comando de status dela (`av_core::Manager::agent_login`): abre processos, então só
/// roda a pedido (o assistente de configuração) e é só do token mestre (fora de `scopes::ROUTES`).
async fn agent_login(State(s): State<AppState>, Path(kind): Path<AgentKind>) -> Response {
    respond(s.manager.agent_login(kind).await)
}

async fn agent_models(
    State(s): State<AppState>,
    Path(kind): Path<AgentKind>,
    Query(q): Query<ModelsQuery>,
) -> Response {
    if q.cached {
        return Json(s.manager.cached_models(kind)).into_response();
    }
    respond(s.manager.models(kind, q.refresh).await)
}
