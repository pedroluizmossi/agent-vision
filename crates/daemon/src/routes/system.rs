//! Saúde do daemon, o que não está bem (`/api/problems`), o pedido para ele parar (`av daemon stop`), informações do sistema, consumo de memória e CPU (`crate::usage`) e as CLIs dos
//! agents (versão, modelos e login).
//!
//! - `GET /api/system` é o que quase não muda desde a subida (a aba Sistema lê ao abrir e a pedido);
//!   `GET /api/health` leva o que muda a toda hora, também o gasto das últimas 24 h. Banco só por
//!   `off_runtime`.
//! - Nada de segredo sai daqui: das variáveis, só o nome das definidas (`env_set`, lista fechada em
//!   `PANEL_ENV`); da chave dos benchmarks, só se ela existe.

use av_core::AgentKind;
use axum::extract::{Extension, Path, Query, State};
use axum::response::{IntoResponse, Response};
use axum::http::StatusCode;
use axum::routing::{get, post, put};
use axum::{Json, Router};
use av_core::BinarySource;
use serde::{Deserialize, Serialize};
use serde_json::json;

use super::{ApiResult, blocking, error, off_runtime, respond};
use crate::AppState;
use crate::logging::{self, read::{Filter, Level}};
use crate::scopes::Caller;

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/health", get(health))
        .route("/api/shutdown", post(shutdown))
        .route("/api/system", get(system))
        .route("/api/system/tools", get(system_tools))
        .route("/api/setup/tools", get(setup_tools))
        .route("/api/logs", get(logs))
        .route("/api/problems", get(problems))
        .route("/api/resource-limits", get(resource_limits).put(set_resource_limits))
        .route("/api/awake", get(awake).put(set_awake))
        .route("/api/subtask-limits", put(set_subtask_limits))
        .route("/api/system/live-sessions", get(live_sessions))
        .route("/api/system/live-sessions/close-idle", post(close_idle_live_sessions))
        .route("/api/system/live-sessions/{id}/close", post(close_live_session))
        .route("/api/usage", get(usage))
        .route("/api/agents", get(agents))
        .route("/api/agents/{kind}/models", get(agent_models))
        .route("/api/agents/{kind}/version", get(agent_version))
        .route("/api/agents/{kind}/login", get(agent_login))
}

/// Barato o bastante para a CLI usar como "o daemon está no ar?" e para a aba Sistema reler.
/// Responde sem credencial; sem o token mestre (também com um token com escopo) só diz que está
/// no ar, a versão e se está parando. Com ele vai também o que muda a toda hora (tarefas, ouvintes, terminais e serviços),
/// para a aba Sistema não precisar reler `GET /api/system`, que quase não muda.
async fn health(State(s): State<AppState>, caller: Option<Extension<Caller>>) -> Json<serde_json::Value> {
    let stopping = *s.stage.borrow() != crate::Stage::Serving;
    if !caller.is_some_and(|Extension(c)| c.is_master()) {
        let mut health = json!({ "ok": true, "version": env!("CARGO_PKG_VERSION") });
        if stopping {
            health["stopping"] = true.into();
        }
        return Json(health);
    }
    let manager = s.manager.clone();
    let (health, automations) = match off_runtime(move || (manager.health(), manager.automations())).await {
        Ok((health, automations)) => (Some(health), automations.ok()),
        Err(_) => (None, None),
    };
    Json(json!({
        "ok": true,
        "version": env!("CARGO_PKG_VERSION"),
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
        "automations": automations,
        "started_by": s.system.started_by,
        "stopping": stopping,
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
        None => error(StatusCode::CONFLICT, "este daemon roda dentro de quem o abriu e termina junto (o do app, quando o app fecha)"),
    }
}

#[derive(Deserialize)]
struct ProblemsQuery {
    #[serde(default)]
    check: bool,
}

/// O que não está bem agora e o que resolve ([`av_core::problems`]). Barato; `?check=true` confere antes a versão e o login das
/// CLIs e dos serviços, e aí abre processos e leva segundos.
async fn problems(State(s): State<AppState>, Query(q): Query<ProblemsQuery>) -> Response {
    respond(s.manager.problems(q.check).await)
}

async fn live_sessions(State(s): State<AppState>) -> Json<serde_json::Value> {
    let manager = s.manager.clone();
    let limits = manager.limits();
    let sessions = off_runtime(move || manager.list_live_sessions()).await.unwrap_or_default();
    Json(json!({
        "sessions": sessions,
        "limit": limits.live_sessions,
        "idle_secs": limits.live_idle_secs,
    }))
}

async fn close_live_session(State(s): State<AppState>, Path(id): Path<uuid::Uuid>) -> ApiResult {
    let manager = s.manager.clone();
    let closed = off_runtime(move || manager.close_idle_live_session(id)).await??;
    Ok(Json(json!({ "closed": closed })).into_response())
}

async fn close_idle_live_sessions(State(s): State<AppState>) -> Json<serde_json::Value> {
    let manager = s.manager.clone();
    let closed = off_runtime(move || manager.close_idle_live_sessions()).await.unwrap_or(0);
    Json(json!({ "closed": closed }))
}

/// Memória e CPU do daemon e dos serviços com processo. Mede na hora (com cache curto), fora das
/// threads do runtime; os grupos vêm só do estado dos serviços.
async fn usage(State(s): State<AppState>) -> ApiResult {
    let (usage, processes) = (s.usage.clone(), s.services.processes());
    Ok(Json(off_runtime(move || usage.report(processes)).await?).into_response())
}

/// Um executável que o daemon procura: o que foi pedido, de onde veio o pedido e o que foi achado.
#[derive(Serialize)]
struct Binary {
    requested: String,
    source: BinarySource,
    env_var: &'static str,
    path: Option<String>,
}

impl Binary {
    /// `configured`: o valor da variável (vazio vale como não definida); sem ele, `default` no PATH.
    fn resolve(env_var: &'static str, configured: Option<String>, default: &str) -> Self {
        let (requested, source) = match configured.filter(|v| !v.trim().is_empty()) {
            Some(value) => (value, BinarySource::Env),
            None => (default.to_owned(), BinarySource::Path),
        };
        let path = which::which(&requested).ok().map(|p| p.display().to_string());
        Self { requested, source, env_var, path }
    }
}

/// Confere as ferramentas externas de verdade: a CLI que guarda o login de cada provedor (versão e conta) e o
/// editor.
async fn system_tools(State(s): State<AppState>) -> Json<serde_json::Value> {
    let integrations = s.tool_checks.run(|| crate::plugins::providers::check_logins(&s.plugin_hosts)).await;
    let program = s.system.editor.first().cloned().unwrap_or_default();
    let mut editor = Binary::resolve("AV_EDITOR", Some(program), "");
    editor.source = editor_source();
    Json(json!({
        "integrations": integrations,
        "editor": {
            "command": s.system.editor.join(" "),
            "path": editor.path,
            "requested": editor.requested,
            "source": editor.source,
            "env_var": editor.env_var,
        },
    }))
}

/// Os programas de que as instruções de instalação dependem, para o assistente de configuração só sugerir o que funciona aqui.
async fn setup_tools() -> ApiResult<Json<serde_json::Value>> {
    Ok(Json(
        off_runtime(|| {
            json!({
                "os": std::env::consts::OS,
                "git": SetupTool::find("git"),
                "npm": SetupTool::find("npm"),
                "winget": SetupTool::find("winget"),
            })
        })
        .await?,
    ))
}

#[derive(Serialize)]
struct SetupTool {
    /// Onde o daemon o acha.
    path: Option<std::path::PathBuf>,
    /// Está instalado, mas fora do PATH deste daemon, que abriu antes: só reabrindo ele o usa.
    needs_restart: bool,
}

impl SetupTool {
    fn find(name: &str) -> Self {
        let path = which::which(name).ok();
        let needs_restart = path.is_none() && installed_outside_path(name);
        Self { path, needs_restart }
    }
}

/// Os lugares em que o instalador do Git e o do Node põem os programas no Windows.
#[cfg(windows)]
fn installed_outside_path(name: &str) -> bool {
    let file = match name {
        "git" => r"Git\cmd\git.exe",
        "npm" => r"nodejs\npm.cmd",
        _ => return false,
    };
    let machine = std::env::var_os("ProgramFiles").map(std::path::PathBuf::from);
    let user = std::env::var_os("LOCALAPPDATA").map(|dir| std::path::PathBuf::from(dir).join("Programs"));
    machine.into_iter().chain(user).any(|dir| dir.join(file).is_file())
}

#[cfg(not(windows))]
fn installed_outside_path(_: &str) -> bool {
    false
}

/// O editor veio de `AV_EDITOR` ou é o padrão (`code`).
fn editor_source() -> BinarySource {
    if std::env::var("AV_EDITOR").is_ok_and(|v| !v.trim().is_empty()) { BinarySource::Env } else { BinarySource::Path }
}

/// As variáveis do daemon que a aba Sistema mostra. `env_set` de `GET /api/system` diz quais estão
/// definidas (só o nome, nunca o valor): sem a variável, o valor em uso é o padrão. Ficam de fora as que
/// guardam segredo (`AV_TOKEN`, a chave dos benchmarks, que tem `benchmarks.key_configured`) e as que não
/// configuram o daemon.
const PANEL_ENV: &[&str] = &[
    "AV_ADDR", "AV_MACHINES_ADDR", "AV_REMOTE_CACHE_MB", "AV_REMOTE_CODE_MB", "AV_DB", "AV_DB_BACKUP", "AV_WORKTREES", "AV_PROJECTS", "AV_CLONE_HOSTS", "AV_SKILLS_DIR", "AV_PLUGINS_DIR",
    "AV_CLAUDE_BIN", "AV_CODEX_BIN", "AV_OMP_BIN", "AV_AGY_BIN", "AV_GH_BIN", "AV_AZ_BIN",
    "AV_AI_MEMORY_BIN", "AV_BWRAP_BIN", "AV_EDITOR", "AV_SHELL",
    "AV_MAX_DEPTH", "AV_MAX_SUBTASKS", "AV_MAX_TREE_TASKS", "AV_TREE_TASKS_WINDOW_HOURS", "AV_MAX_WATCHES", "AV_MAX_FINDING_WAKES",
    "AV_WORK_RETRIES", "AV_WORK_CORRECTIONS", "AV_WORK_TIMEOUT_SECS", "AV_WORK_FALLBACK_PRESET",
    "AV_MAX_RUNNING", "AV_RETRY_DELAY", "AV_PRUNE_DAYS", "AV_RESUME_INTERRUPTED", "AV_REPO_STATUS_SECS",
    "AV_LIVE_SESSIONS", "AV_LIVE_IDLE_SECS", "AV_LIVE_BACKGROUND_SECS", "AV_PERMISSION_TIMEOUT_SECS",
    "AV_BOT_RUNS_PER_HOUR", "AV_ASSISTANT_ACTIONS_PER_HOUR",
    "AV_SESSION_SCAN_SECS", "AV_SESSION_WATCH_SECS", "AV_WORK_WATCH_SECS", "AV_BOT_PR_WATCH_SECS",
    "AV_TASK_PR_WATCH_SECS", "AV_IDLE_WATCH_FACTOR", "AV_SCHEDULES",
    "AV_SERVICE_STOP_SECS", "AV_SERVICE_HEALTH_SECS", "AV_TASK_SERVICES_MAX", "AV_JDK_DIRS",
    "AV_CREDENTIAL_TTL_SECS", "AV_STDIO_IDLE_SECS", "AV_TOOL_OUTPUT_CHARS", "AV_CLAUDE_PLAN_TOOLS", "AV_AGENT_PLAN", "AV_SIBLING_NOTES", "AV_CODEX_REASONING_SUMMARY", "AV_CLAUDE_THINKING_SUMMARY", "AV_AGENT_QUESTIONS", "AV_CONVERSATION_LINKS", "AV_PANEL_FIXES",
    "AV_CLAUDE_HOMES", "AV_LIMITS_DIR",
    "AV_BENCHMARKS_TTL_HOURS",
    "AV_LOG", "AV_LOG_MB",
];

/// O sandbox dos plugins como a aba Sistema o mostra.
#[derive(Serialize)]
#[serde(untagged)]
enum SandboxInfo {
    Ready { available: bool, tool: String, version: String },
    Unavailable { available: bool, kind: crate::sandbox::Unavailable, reason: String },
}

/// `GET /api/system`: como este daemon está rodando. Só leitura e quase tudo fixo desde a subida (o que
/// muda a toda hora vai no `GET /api/health`). O app espelha à mão em `SystemInfo` (`app/src/api.ts`), e o
/// teste `system_info_bate_com_o_app` confere os nomes dos campos.
#[derive(Serialize)]
struct SystemInfo {
    version: &'static str,
    addr: String,
    /// A porta das outras máquinas (`AV_MACHINES_ADDR`); `None`: desligada.
    machines_addr: Option<String>,
    /// O teto da cópia das conversas de outras máquinas, em MB (`AV_REMOTE_CACHE_MB`); 0: sem limite.
    remote_cache_mb: u64,
    /// O maior pacote de commits trocado com outra máquina, em MB (`AV_REMOTE_CODE_MB`); 0: sem limite.
    remote_code_mb: u64,
    pid: u32,
    /// `av` quando sobe por `av daemon`; o binário do app quando foi ele que abriu.
    executable: Option<String>,
    started_at: String,
    db_path: String,
    /// Uma cópia do banco antes de abri-lo em outra versão (`AV_DB_BACKUP`).
    db_backup: bool,
    worktrees: String,
    /// Pasta dos projetos clonados (`AV_PROJECTS`).
    projects_dir: String,
    /// Servidores de onde tokens com escopo podem clonar (`AV_CLONE_HOSTS`).
    clone_hosts: Vec<String>,
    mcp_url: Option<String>,
    /// Os valores em uso.
    limits: av_core::Limits,
    /// Os três que o usuário muda no app: faixa, o que está salvo e o que o ambiente trava.
    subtask_limits: av_core::manager::SubtaskLimits,
    /// As tarefas novas aprendem a montar painéis (`PUT /api/panels`).
    panels: bool,
    /// As suítes fixas que conferem as entregas (`check` do projeto e do plano), com o comando por extenso.
    check_suites: Vec<serde_json::Value>,
    editor: String,
    /// `env` com `AV_EDITOR`; `path` é o padrão (`code`).
    editor_source: BinarySource,
    session_scan_secs: u64,
    session_watch_secs: u64,
    work_watch_secs: u64,
    /// Vigia de PRs dos bots (`AV_BOT_PR_WATCH_SECS`): relê os PRs acompanhados.
    bot_pr_watch_secs: u64,
    task_pr_watch_secs: u64,
    /// Quantas vezes menos as vigias leem sem ninguém olhando (`AV_IDLE_WATCH_FACTOR`).
    idle_watch_factor: u32,
    /// Relógio dos agendamentos (`AV_SCHEDULES`): desligado, nada roda sozinho na hora marcada.
    schedules_enabled: bool,
    benchmarks: serde_json::Value,
    /// Shell dos terminais soltos e dos comandos dos serviços (`AV_SHELL`) e a sintaxe dele.
    shell: String,
    shell_kind: av_core::shell::ShellKind,
    service_stop_secs: u64,
    service_health_secs: u64,
    task_services_max: usize,
    /// Conexões (decisão 0013): validade da credencial por comando e ociosidade dos servidores stdio.
    credential_ttl_secs: u64,
    stdio_idle_secs: u64,
    tool_output_chars: usize,
    /// O Claude Code recebe as ferramentas de plano (`AV_CLAUDE_PLAN_TOOLS`), de onde sai o plano à vista.
    claude_plan_tools: bool,
    /// Os agents são orientados a manter o plano à vista em trabalho longo (`AV_AGENT_PLAN`).
    agent_plan: bool,
    /// O daemon pede ao Codex o resumo do raciocínio (`AV_CODEX_REASONING_SUMMARY`).
    codex_reasoning_summary: bool,
    /// O daemon pede ao Claude Code o resumo do raciocínio (`AV_CLAUDE_THINKING_SUMMARY`).
    claude_thinking_summary: bool,
    /// As tarefas do usuário aprendem a deixar perguntas para ele (`AV_AGENT_QUESTIONS`).
    agent_questions: bool,
    /// As subtarefas de uma mesma tarefa podem se avisar (`AV_SIBLING_NOTES`).
    sibling_notes: bool,
    /// Os PRs e as issues entram sozinhos na conversa (`AV_CONVERSATION_LINKS`).
    conversation_links: bool,
    /// Correções seguidas de um painel (`AV_PANEL_FIXES`).
    panel_fixes: u32,
    skills_dir: String,
    /// Pastas extras de JDKs das sugestões de serviço (`AV_JDK_DIRS`), além dos lugares conhecidos.
    jdk_dirs: Vec<String>,
    /// Pasta dos plugins (`AV_PLUGINS_DIR` ou `plugins` ao lado do banco).
    plugins_dir: Option<String>,
    /// Sandbox dos plugins: a ferramenta e a versão, ou por que está indisponível (plugins bloqueados).
    windows_plugin_trust: bool,
    plugin_sandbox: SandboxInfo,
    /// O bubblewrap pedido em `AV_BWRAP_BIN` (Linux); vazio: o `bwrap` do PATH.
    bwrap_bin: Option<String>,
    claude_homes: Vec<String>,
    limits_dir: Option<String>,
    formats: Vec<av_core::formats::FormatStats>,
    /// Quais das variáveis de [`PANEL_ENV`] estão definidas (não vazias) no ambiente do daemon.
    env_set: Vec<&'static str>,
    /// O log deste processo (`crate::logging`): o arquivo, o filtro (`AV_LOG`) e o teto em MB (`AV_LOG_MB`).
    log_path: Option<String>,
    log_filter: Option<String>,
    log_max_mb: Option<u64>,
    /// A pasta do usuário do daemon (`av_core::paths::home`): o "Copiar diagnóstico" troca por `~`.
    home: Option<String>,
}

#[derive(Deserialize)]
struct LogsQuery {
    /// `app`, `daemon` ou `cef`. Sem ele, o do app e o do daemon juntos.
    file: Option<String>,
    /// Deste nível para cima.
    level: Option<Level>,
    #[serde(default)]
    q: String,
    limit: Option<usize>,
}

const DEFAULT_LOG_LINES: usize = 200;
const MAX_LOG_LINES: usize = 1000;

/// Os últimos registros dos logs do agent-vision ([`crate::logging`]). Lê os arquivos, e não a memória: o do app aparece também com o
/// daemon separado. Só o token mestre: um agent não precisa dos caminhos e das falhas das outras tarefas.
async fn logs(State(s): State<AppState>, Query(q): Query<LogsQuery>) -> ApiResult {
    let Some(dir) = logging::dir_for(&s.system.db_path) else {
        return Err(error(StatusCode::NOT_FOUND, "este daemon não grava log em arquivo").into());
    };
    if let Some(name) = &q.file && !logging::FILES.contains(&name.as_str()) {
        return Err(error(StatusCode::BAD_REQUEST, "arquivo de log desconhecido: use app, daemon ou cef").into());
    }
    let filter = Filter { level: q.level.unwrap_or(Level::Info), text: q.q, limit: q.limit.unwrap_or(DEFAULT_LOG_LINES).clamp(1, MAX_LOG_LINES) };
    let read = move || {
        let files = logging::read::files(&dir);
        let entries = match &q.file {
            Some(name) => logging::read::tail(&logging::file_in(&dir, name), &filter),
            None => logging::read::tail_both(&dir, &filter),
        };
        json!({ "dir": dir.display().to_string(), "file": q.file, "files": files, "entries": entries })
    };
    Ok(Json(off_runtime(read).await?).into_response())
}

/// O limite de CPU e memória (`av_core::limits`). Só o token mestre: um agent não muda o próprio teto.
async fn resource_limits(State(s): State<AppState>) -> Response {
    respond(blocking(&s.manager, |m| m.resource_limits()).await)
}

async fn set_resource_limits(State(s): State<AppState>, Json(settings): Json<av_core::limits::ResourceLimits>) -> Response {
    respond(blocking(&s.manager, move |m| m.set_resource_limits(settings)).await)
}

/// Não deixar o computador dormir com um agent trabalhando (`av_core::awake`): só do token mestre (sem linha em `scopes::ROUTES`).
async fn awake(State(s): State<AppState>) -> Response {
    respond(blocking(&s.manager, |m| m.awake()).await)
}

async fn set_awake(State(s): State<AppState>, Json(settings): Json<av_core::awake::AwakeSettings>) -> Response {
    respond(s.manager.set_awake(settings).await)
}

/// Os limites de subtarefas (`av_core::manager::SubtaskLimits`), aplicados sem reiniciar. Só o token mestre: um agent não
/// aumenta o próprio teto.
async fn set_subtask_limits(State(s): State<AppState>, Json(change): Json<av_core::manager::SubtaskLimitsPatch>) -> Response {
    respond(blocking(&s.manager, move |m| m.set_subtask_limits(change)).await)
}

/// Como este daemon está rodando: processo, armazenamento e orquestração. Só leitura.
async fn system(State(s): State<AppState>) -> ApiResult<Json<SystemInfo>> {
    // O teste real do sandbox roda uma vez (o hospedeiro já o faz ao subir); depois é só o resultado.
    let plugin_sandbox = match tokio::task::spawn_blocking(s.plugin_hosts.availability_fn()).await {
        Ok(crate::sandbox::Availability::Ready { tool, version }) => {
            SandboxInfo::Ready { available: true, tool: tool.display().to_string(), version }
        }
        Ok(crate::sandbox::Availability::Unavailable { kind, reason }) => SandboxInfo::Unavailable { available: false, kind, reason },
        Err(e) => SandboxInfo::Unavailable {
            available: false,
            kind: crate::sandbox::Unavailable::Broken,
            reason: format!("não deu para conferir o sandbox: {e}"),
        },
    };
    let shell = av_core::shell::Shell::current();
    let panels = blocking(&s.manager, |m| m.panels_enabled()).await?;
    let subtask_limits = blocking(&s.manager, |m| m.subtask_limits()).await?;
    Ok(Json(SystemInfo {
        version: env!("CARGO_PKG_VERSION"),
        addr: s.system.addr.to_string(),
        machines_addr: s.system.machines_addr.map(|addr| addr.to_string()),
        remote_cache_mb: s.system.remote_cache_mb,
        remote_code_mb: s.system.remote_code_mb,
        pid: std::process::id(),
        executable: std::env::current_exe().ok().map(|p| p.display().to_string()),
        started_at: s.system.started_at.to_rfc3339(),
        db_path: s.system.db_path.display().to_string(),
        db_backup: av_core::store::db_backup_enabled(),
        worktrees: s.manager.worktrees_dir().display().to_string(),
        projects_dir: s.manager.clones_dir().display().to_string(),
        clone_hosts: s.system.clone_hosts.clone(),
        mcp_url: s.manager.orchestration_url().map(str::to_owned),
        limits: s.manager.limits(),
        subtask_limits,
        panels,
        check_suites: s.manager.check_suites().into_iter().map(|(value, label)| json!({ "value": value, "label": label })).collect(),
        editor: s.system.editor.join(" "),
        editor_source: editor_source(),
        session_scan_secs: s.system.session_scan_secs,
        session_watch_secs: s.system.session_watch_secs,
        work_watch_secs: s.work_watch.status().interval_secs,
        bot_pr_watch_secs: s.system.bot_pr_watch_secs,
        task_pr_watch_secs: s.system.task_pr_watch_secs,
        idle_watch_factor: s.system.idle_watch_factor,
        schedules_enabled: s.system.schedules,
        benchmarks: s.benchmarks.system_info(&s.manager).await,
        shell: shell.program.display().to_string(),
        shell_kind: shell.kind,
        service_stop_secs: s.system.service_stop_secs,
        service_health_secs: s.system.service_health_secs,
        task_services_max: s.system.task_services_max,
        credential_ttl_secs: s.system.credential_ttl_secs,
        stdio_idle_secs: s.system.stdio_idle_secs,
        tool_output_chars: av_core::adapters::tool_output_chars(),
        claude_plan_tools: av_core::adapters::claude_plan_tools(),
        agent_plan: av_core::adapters::agent_plan(),
        codex_reasoning_summary: av_core::adapters::codex_reasoning_summary(),
        claude_thinking_summary: av_core::adapters::claude_thinking_summary(),
        agent_questions: av_core::adapters::agent_questions(),
        sibling_notes: av_core::adapters::sibling_notes(),
        conversation_links: av_core::manager::links_enabled(),
        panel_fixes: av_core::adapters::panel_fixes(),
        skills_dir: s.manager.skills_dir().display().to_string(),
        jdk_dirs: av_core::service_profiles::jdk::configured_dirs().iter().map(|p| p.display().to_string()).collect(),
        plugins_dir: s.plugins.dir().map(|p| p.display().to_string()),
        windows_plugin_trust: cfg!(windows),
        plugin_sandbox,
        bwrap_bin: std::env::var("AV_BWRAP_BIN").ok().filter(|v| !v.trim().is_empty()),
        claude_homes: s.manager.claude_homes(),
        limits_dir: s.manager.limits_dir().map(|p| p.display().to_string()),
        formats: s.manager.formats(),
        env_set: PANEL_ENV.iter().copied().filter(|name| std::env::var_os(name).is_some_and(|v| !v.is_empty())).collect(),
        log_path: logging::active().map(|log| log.path.display().to_string()),
        log_filter: logging::active().map(|log| log.filter.clone()),
        log_max_mb: logging::active().map(|log| log.max_mb),
        home: av_core::paths::home().map(|p| p.display().to_string()),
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
    /// Conta do Claude Code de quem é o catálogo; sem ela, a principal.
    account: Option<String>,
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
        return Json(s.manager.cached_models(kind, q.account.as_deref())).into_response();
    }
    respond(s.manager.models(kind, q.account.as_deref(), q.refresh).await)
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeSet, HashMap};

    use av_core::{AgentKind, Manager, Store};
    use axum::Router;
    use axum::http::{Method, Request, header};
    use serde_json::{Value, json};
    use tower::ServiceExt;

    use crate::{Config, TEST_TOKEN, router};

    async fn call(app: &Router, uri: &str) -> (u16, Value) {
        send(app, Method::GET, uri, Value::Null, TEST_TOKEN).await
    }

    async fn send(app: &Router, method: Method, uri: &str, body: Value, token: &str) -> (u16, Value) {
        let req = Request::builder()
            .method(method)
            .uri(uri)
            .header(header::HOST, "127.0.0.1:7317")
            .header(header::AUTHORIZATION, format!("Bearer {token}"))
            .header(header::CONTENT_TYPE, "application/json")
            .body(axum::body::Body::from(if body.is_null() { String::new() } else { body.to_string() }))
            .unwrap();
        let resp = app.clone().oneshot(req).await.unwrap();
        let status = resp.status().as_u16();
        let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
    }

    /// Os campos de uma `interface` do `app/src/api.ts` (só o primeiro nível).
    fn ts_fields(name: &str) -> BTreeSet<String> {
        let api = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../app/src/api.ts")).unwrap();
        let start = api.find(&format!("export interface {name} {{")).unwrap_or_else(|| panic!("{name} não está no api.ts"));
        let mut depth = 0i32;
        let mut fields = BTreeSet::new();
        for line in api[start..].lines() {
            let before = depth;
            depth += line.matches('{').count() as i32 - line.matches('}').count() as i32;
            if before == 1 {
                let field = line.trim().split(['?', ':']).next().unwrap_or("");
                if !field.is_empty() && field.chars().all(|c| c.is_ascii_lowercase() || c == '_') {
                    fields.insert(field.to_owned());
                }
            }
            if depth == 0 && before > 0 {
                break;
            }
        }
        fields
    }

    fn keys(value: &Value) -> BTreeSet<String> {
        value.as_object().unwrap().keys().cloned().collect()
    }

    #[tokio::test]
    async fn system_info_e_health_batem_com_os_tipos_do_app() {
        let manager = Manager::new(Store::in_memory().unwrap()).unwrap();
        let app = router(manager, &Config::for_tests());
        let (status, system) = call(&app, "/api/system").await;
        assert_eq!(status, 200);
        assert_eq!(keys(&system), ts_fields("SystemInfo"), "SystemInfo (app/src/api.ts) e GET /api/system divergem");
        let (_, health) = call(&app, "/api/health").await;
        assert_eq!(keys(&health), ts_fields("DaemonHealth"), "DaemonHealth (app/src/api.ts) e GET /api/health divergem");
        // Das variáveis, só nomes da lista fechada.
        let set: Vec<&str> = system["env_set"].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect();
        assert!(set.iter().all(|name| super::PANEL_ENV.contains(name)), "{set:?}");
        assert!(!super::PANEL_ENV.contains(&"AV_TOKEN"));
    }

    #[tokio::test]
    async fn cli_com_caminho_invalido_guarda_o_pedido_e_a_origem() {
        let missing = std::env::temp_dir().join("av-sem-codex/codex");
        let manager = Manager::with_binaries(Store::in_memory().unwrap(), HashMap::from([(AgentKind::Codex, missing.clone())])).unwrap();
        let app = router(manager, &Config::for_tests());
        let (_, agents) = call(&app, "/api/agents").await;
        let codex = agents.as_array().unwrap().iter().find(|a| a["kind"] == "codex").unwrap();
        assert_eq!(codex["available"], false);
        assert_eq!(codex["path"], Value::Null);
        assert_eq!(codex["requested"], missing.display().to_string());
        assert_eq!(codex["source"], "env");
        assert_eq!(codex["env_var"], "AV_CODEX_BIN");
        let claude = agents.as_array().unwrap().iter().find(|a| a["kind"] == "claude_code").unwrap();
        assert_eq!((claude["requested"].as_str(), claude["source"].as_str()), (Some("claude"), Some("path")));
        // A versão de uma CLI que não existe diz qual caminho falhou, e não "não encontrado no PATH".
        let (status, body) = call(&app, "/api/agents/codex/version").await;
        assert_eq!(status, 400, "{body}");
        let message = body["error"].as_str().unwrap();
        assert!(message.contains("AV_CODEX_BIN") && message.contains(&missing.display().to_string()), "{message}");
    }

    #[tokio::test]
    async fn limite_de_compactacao_por_cli_so_pelo_token_mestre() {
        let manager = Manager::with_binaries(Store::in_memory().unwrap(), HashMap::new()).unwrap();
        let app = router(manager, &Config::for_tests());
        let (status, all) = call(&app, "/api/compaction").await;
        assert_eq!((status, all.as_array().unwrap().len()), (200, 4), "{all}");
        let of = |all: &Value| all.as_array().unwrap().iter().find(|s| s["agent"] == "codex").unwrap()["tokens"].clone();
        assert_eq!(of(&all), Value::Null);

        let uri = "/api/compaction/codex";
        let (status, all) = send(&app, Method::PUT, uri, json!({ "tokens": 200_000 }), TEST_TOKEN).await;
        assert_eq!((status, of(&all)), (200, json!(200_000)));
        let (status, body) = send(&app, Method::PUT, uri, json!({ "tokens": 5_000 }), TEST_TOKEN).await;
        assert_eq!((status, &body["code"]), (400, &json!("invalid")));
        let (_, all) = send(&app, Method::PUT, uri, json!({ "tokens": null }), TEST_TOKEN).await;
        assert_eq!(of(&all), Value::Null);

        // Nem um token com todos os escopos alcança a rota.
        let every: Vec<&str> = crate::scopes::ALL.iter().map(|(name, _)| *name).collect();
        let (_, created) = send(&app, Method::POST, "/api/tokens", json!({ "name": "tudo", "scopes": every }), TEST_TOKEN).await;
        let (status, _) = send(&app, Method::PUT, uri, json!({ "tokens": 200_000 }), created["token"].as_str().unwrap()).await;
        assert_eq!(status, 403);
    }

    #[tokio::test]
    async fn computador_acordado_nasce_ligado_so_na_tomada_e_so_o_token_mestre_muda() {
        let manager = Manager::with_binaries(Store::in_memory().unwrap(), HashMap::new()).unwrap();
        let app = router(manager, &Config::for_tests());
        let uri = "/api/awake";
        // Sem o `serve`, ninguém pede nada ao sistema.
        let fresh = json!({ "settings": { "enabled": true, "on_battery": false }, "state": "unavailable", "reason": null });
        assert_eq!(call(&app, uri).await, (200.try_into().unwrap(), fresh));
        let (status, body) = send(&app, Method::PUT, uri, json!({ "enabled": false, "on_battery": true }), TEST_TOKEN).await;
        assert_eq!((status, &body["state"], &body["settings"]["on_battery"]), (200, &json!("off"), &json!(true)));
        assert_eq!(call(&app, uri).await.1, body);

        let every: Vec<&str> = crate::scopes::ALL.iter().map(|(name, _)| *name).collect();
        let (_, created) = send(&app, Method::POST, "/api/tokens", json!({ "name": "tudo", "scopes": every }), TEST_TOKEN).await;
        let (status, _) = send(&app, Method::PUT, uri, json!({ "enabled": true }), created["token"].as_str().unwrap()).await;
        assert_eq!(status, 403);
    }

    #[tokio::test]
    async fn code_mode_nasce_desligado_e_so_o_token_mestre_muda() {
        let manager = Manager::with_binaries(Store::in_memory().unwrap(), HashMap::new()).unwrap();
        let app = router(manager, &Config::for_tests());
        let uri = "/api/claude-code-mode";
        assert_eq!(call(&app, uri).await, (200.try_into().unwrap(), json!({ "enabled": false, "blocked_by": [] })));
        let (status, body) = send(&app, Method::PUT, uri, json!({ "enabled": true }), TEST_TOKEN).await;
        assert_eq!((status, &body["enabled"]), (200, &json!(true)));
        assert_eq!(call(&app, uri).await.1["enabled"], true);

        let every: Vec<&str> = crate::scopes::ALL.iter().map(|(name, _)| *name).collect();
        let (_, created) = send(&app, Method::POST, "/api/tokens", json!({ "name": "tudo", "scopes": every }), TEST_TOKEN).await;
        let (status, _) = send(&app, Method::PUT, uri, json!({ "enabled": false }), created["token"].as_str().unwrap()).await;
        assert_eq!(status, 403);
    }

    #[tokio::test]
    async fn encurtar_o_historico_e_so_do_token_mestre_e_nasce_desligado() {
        let manager = Manager::with_binaries(Store::in_memory().unwrap(), HashMap::new()).unwrap();
        let app = router(manager, &Config::for_tests());
        let uri = "/api/history-retention";
        let run = "/api/history-retention/run";
        assert_eq!(call(&app, uri).await, (200.try_into().unwrap(), json!({ "days": null })));
        assert_eq!(send(&app, Method::PUT, uri, json!({ "days": 90 }), TEST_TOKEN).await, (200.try_into().unwrap(), json!({ "days": 90 })));
        assert_eq!(call(&app, uri).await.1, json!({ "days": 90 }));
        assert_eq!(send(&app, Method::PUT, uri, json!({ "days": 7 }), TEST_TOKEN).await.0, 400);
        let nothing = json!({ "tasks": 0, "bytes": 0, "dry_run": true, "freed_bytes": 0 });
        assert_eq!(send(&app, Method::POST, run, json!({ "days": 7, "dry_run": true }), TEST_TOKEN).await, (200.try_into().unwrap(), nothing));
        assert_eq!(send(&app, Method::POST, run, json!({ "days": 0 }), TEST_TOKEN).await.0, 400);

        let every: Vec<&str> = crate::scopes::ALL.iter().map(|(name, _)| *name).collect();
        let (_, created) = send(&app, Method::POST, "/api/tokens", json!({ "name": "tudo", "scopes": every }), TEST_TOKEN).await;
        let token = created["token"].as_str().unwrap();
        assert_eq!(send(&app, Method::PUT, uri, json!({ "days": null }), token).await.0, 403);
        assert_eq!(send(&app, Method::POST, run, json!({ "days": 7 }), token).await.0, 403);
    }

    #[tokio::test]
    async fn encerrar_e_limpar_worktrees_e_so_do_token_mestre() {
        let manager = Manager::with_binaries(Store::in_memory().unwrap(), HashMap::new()).unwrap();
        let app = router(manager, &Config::for_tests());
        let (close, builds, run) = ("/api/close-when-merged", "/api/build-cleanup", "/api/build-cleanup/run");
        assert_eq!(call(&app, close).await, (200.try_into().unwrap(), json!({ "enabled": true })));
        assert_eq!(send(&app, Method::PUT, close, json!({ "enabled": false }), TEST_TOKEN).await.1, json!({ "enabled": false }));
        assert_eq!(call(&app, close).await.1, json!({ "enabled": false }));
        assert_eq!(call(&app, builds).await, (200.try_into().unwrap(), json!({ "days": 7 })));
        for days in [json!(30), json!(null)] {
            assert_eq!(send(&app, Method::PUT, builds, json!({ "days": days }), TEST_TOKEN).await.1, json!({ "days": days }));
            assert_eq!(call(&app, builds).await.1, json!({ "days": days }));
        }
        assert_eq!(send(&app, Method::PUT, builds, json!({ "days": 2 }), TEST_TOKEN).await.0, 400);
        let nothing = json!({ "tasks": 0, "bytes": 0, "skipped": 0, "dry_run": true });
        assert_eq!(send(&app, Method::POST, run, json!({ "days": 0, "dry_run": true }), TEST_TOKEN).await, (200.try_into().unwrap(), nothing));
        assert_eq!(send(&app, Method::POST, run, json!({ "days": 2, "dry_run": true }), TEST_TOKEN).await.0, 400);

        let every: Vec<&str> = crate::scopes::ALL.iter().map(|(name, _)| *name).collect();
        let (_, created) = send(&app, Method::POST, "/api/tokens", json!({ "name": "tudo", "scopes": every }), TEST_TOKEN).await;
        let token = created["token"].as_str().unwrap();
        assert_eq!(send(&app, Method::PUT, close, json!({ "enabled": true }), token).await.0, 403);
        assert_eq!(send(&app, Method::PUT, builds, json!({ "days": 1 }), token).await.0, 403);
        assert_eq!(send(&app, Method::POST, run, json!({ "days": 0, "dry_run": true }), token).await.0, 403);
    }

    #[tokio::test]
    async fn ajudas_ao_agent_mudam_uma_a_uma_e_so_pelo_token_mestre() {
        let manager = Manager::with_binaries(Store::in_memory().unwrap(), HashMap::new()).unwrap();
        let app = router(manager, &Config::for_tests());
        let uri = "/api/agent-helpers";
        let fresh = json!({ "turn_notes": true, "resume_on_limit": false, "suggest_tasks": true, "wrap_up": true });
        assert_eq!(call(&app, uri).await, (200.try_into().unwrap(), fresh));
        let changed = json!({ "turn_notes": true, "resume_on_limit": true, "suggest_tasks": true, "wrap_up": true });
        assert_eq!(send(&app, Method::PUT, uri, json!({ "resume_on_limit": true }), TEST_TOKEN).await, (200.try_into().unwrap(), changed.clone()));
        assert_eq!(call(&app, uri).await.1, changed);
        assert_eq!(send(&app, Method::PUT, uri, json!({ "outra": true }), TEST_TOKEN).await.0, 422);

        let every: Vec<&str> = crate::scopes::ALL.iter().map(|(name, _)| *name).collect();
        let (_, created) = send(&app, Method::POST, "/api/tokens", json!({ "name": "tudo", "scopes": every }), TEST_TOKEN).await;
        let token = created["token"].as_str().unwrap();
        let task = uuid::Uuid::new_v4();
        assert_eq!(send(&app, Method::PUT, uri, json!({ "wrap_up": false }), token).await.0, 403);
        assert_eq!(send(&app, Method::POST, &format!("/api/tasks/{task}/suggestions/1"), json!({ "action": "start" }), token).await.0, 403);
        for method in [Method::PUT, Method::DELETE] {
            assert_eq!(send(&app, method, &format!("/api/tasks/{task}/limit-resume"), json!({}), token).await.0, 403);
        }
        // A tarefa não existe, mas a rota chega ao core.
        assert_eq!(send(&app, Method::POST, &format!("/api/tasks/{task}/suggestions/1"), json!({ "action": "start" }), TEST_TOKEN).await.0, 404);
        for method in [Method::PUT, Method::DELETE] {
            assert_eq!(send(&app, method, &format!("/api/tasks/{task}/limit-resume"), json!({}), TEST_TOKEN).await.0, 404);
        }
    }

    #[tokio::test]
    async fn worktreeinclude_nasce_ligado_e_so_o_token_mestre_muda() {
        let manager = Manager::with_binaries(Store::in_memory().unwrap(), HashMap::new()).unwrap();
        let app = router(manager, &Config::for_tests());
        let uri = "/api/worktree-include";
        assert_eq!(call(&app, uri).await, (200.try_into().unwrap(), json!({ "enabled": true })));
        let (status, body) = send(&app, Method::PUT, uri, json!({ "enabled": false }), TEST_TOKEN).await;
        assert_eq!((status, body), (200.try_into().unwrap(), json!({ "enabled": false })));
        assert_eq!(call(&app, uri).await.1["enabled"], false);

        let every: Vec<&str> = crate::scopes::ALL.iter().map(|(name, _)| *name).collect();
        let (_, created) = send(&app, Method::POST, "/api/tokens", json!({ "name": "tudo", "scopes": every }), TEST_TOKEN).await;
        let (status, _) = send(&app, Method::PUT, uri, json!({ "enabled": true }), created["token"].as_str().unwrap()).await;
        assert_eq!(status, 403);
    }

    #[tokio::test]
    async fn canal_de_atualizacao_e_salvo_so_pelo_token_mestre() {
        use av_core::update::UpdateChannel;
        if av_core::update::url_override().is_some() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let manager = Manager::with_limits(Store::in_memory().unwrap(), HashMap::new(), av_core::Limits::default()).unwrap();
        let app = router(manager, &Config { db_path: dir.path().join("agent-vision.db"), ..Config::for_tests() });
        let uri = "/api/update/channel";
        let (status, info) = call(&app, uri).await;
        assert_eq!((status, &info["channel"], &info["locked"]), (200, &json!("stable"), &json!(false)));
        let (status, _) = send(&app, Method::PUT, uri, json!({ "channel": "beta" }), TEST_TOKEN).await;
        assert_eq!(status, if UpdateChannel::BETA_SUPPORTED { 200 } else { 400 });
        let wanted = if UpdateChannel::BETA_SUPPORTED { "beta" } else { "stable" };
        assert_eq!(call(&app, uri).await.1["channel"], wanted);
        let (status, _) = send(&app, Method::PUT, uri, json!({ "channel": "noite" }), TEST_TOKEN).await;
        assert_eq!(status, 422);

        // Nem um token com todos os escopos alcança a rota.
        let every: Vec<&str> = crate::scopes::ALL.iter().map(|(name, _)| *name).collect();
        let (_, created) = send(&app, Method::POST, "/api/tokens", json!({ "name": "tudo", "scopes": every }), TEST_TOKEN).await;
        let (status, _) = send(&app, Method::PUT, uri, json!({ "channel": "stable" }), created["token"].as_str().unwrap()).await;
        assert_eq!(status, 403);
    }

    #[tokio::test]
    async fn limites_de_subtarefas_mudam_na_hora_so_pelo_token_mestre() {
        use av_core::manager::PinnedLimits;
        let limits = av_core::Limits {
            max_depth: 3,
            pinned: PinnedLimits { max_depth: true, ..Default::default() },
            ..av_core::Limits::default()
        };
        let manager = Manager::with_limits(Store::in_memory().unwrap(), HashMap::new(), limits).unwrap();
        let app = router(manager.clone(), &Config::for_tests());
        let uri = "/api/subtask-limits";
        let (status, saved) = send(&app, Method::PUT, uri, json!({ "max_active": 6 }), TEST_TOKEN).await;
        assert_eq!(status, 200, "{saved}");
        assert_eq!((&saved["max_active"]["value"], &saved["max_active"]["saved"]), (&json!(6), &json!(6)));
        let (_, system) = call(&app, "/api/system").await;
        assert_eq!((&system["limits"]["max_active"], &system["limits"]["max_depth"]), (&json!(6), &json!(3)));
        assert_eq!(system["subtask_limits"], saved);
        assert_eq!((&saved["max_depth"]["locked"], &saved["max_depth"]["env_var"]), (&json!(true), &json!("AV_MAX_DEPTH")));

        // O campo do ambiente é recusado, e o resto do pedido vai junto.
        let (status, body) = send(&app, Method::PUT, uri, json!({ "max_active": 8, "max_depth": 1 }), TEST_TOKEN).await;
        assert_eq!((status, &body["code"]), (409, &json!("conflict")));
        assert!(body["error"].as_str().unwrap().contains("AV_MAX_DEPTH"), "{body}");
        let (status, body) = send(&app, Method::PUT, uri, json!({ "max_active": 0 }), TEST_TOKEN).await;
        assert_eq!((status, &body["code"]), (400, &json!("invalid")));
        assert_eq!(manager.limits().max_active, 6);

        // Nem um token com todos os escopos alcança a rota.
        let every: Vec<&str> = crate::scopes::ALL.iter().map(|(name, _)| *name).collect();
        let (_, created) = send(&app, Method::POST, "/api/tokens", json!({ "name": "tudo", "scopes": every }), TEST_TOKEN).await;
        let scoped = created["token"].as_str().unwrap_or_else(|| panic!("{created}"));
        assert_eq!(send(&app, Method::PUT, uri, json!({ "max_active": 9 }), scoped).await.0, 403);
        assert_eq!(manager.limits().max_active, 6);

        let (_, reset) = send(&app, Method::PUT, uri, json!({ "max_active": null }), TEST_TOKEN).await;
        assert_eq!((&reset["max_active"]["value"], &reset["max_active"]["saved"]), (&json!(10), &Value::Null));
    }

    #[test]
    fn binario_vazio_vale_o_padrao_do_path() {
        let padrao = super::Binary::resolve("AV_TESTE_BIN", Some("  ".into()), "teste");
        assert_eq!((padrao.requested.as_str(), padrao.source), ("teste", av_core::BinarySource::Path));
        let pedido = super::Binary::resolve("AV_TESTE_BIN", Some("/nao/existe/teste".into()), "teste");
        assert_eq!((pedido.requested.as_str(), pedido.source, pedido.path), ("/nao/existe/teste", av_core::BinarySource::Env, None));
    }
}
