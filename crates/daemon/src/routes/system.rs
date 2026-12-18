//! Saúde do daemon, o pedido para ele parar (`av daemon stop`), informações do sistema, consumo de memória e CPU (`crate::usage`) e as CLIs dos
//! agents (versão, modelos e login).
//!
//! - `GET /api/system` é o que quase não muda desde a subida (a aba Sistema lê ao abrir e a pedido);
//!   `GET /api/health` leva o que muda a toda hora, também o gasto das últimas 24 h. Banco só por
//!   `off_runtime`.
//! - Nada de segredo sai daqui: das variáveis, só o nome das definidas (`env_set`, lista fechada em
//!   `PANEL_ENV`); da chave dos benchmarks, só a origem.

use av_core::AgentKind;
use axum::extract::{Extension, Path, Query, State};
use axum::response::{IntoResponse, Response};
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use av_core::BinarySource;
use serde::{Deserialize, Serialize};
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
/// no ar e a versão. Com ele vai também o que muda a toda hora (tarefas, ouvintes, gasto das últimas 24 h),
/// para a aba Sistema não precisar reler `GET /api/system`, que quase não muda.
async fn health(State(s): State<AppState>, caller: Option<Extension<Caller>>) -> Json<serde_json::Value> {
    if !caller.is_some_and(|Extension(c)| c.is_master()) {
        return Json(json!({ "ok": true, "version": env!("CARGO_PKG_VERSION") }));
    }
    let manager = s.manager.clone();
    // O banco fica fora das threads do runtime (`AGENTS.md`): contagens e gasto numa ida só.
    let read = off_runtime(move || (manager.health(), Spent::read(&manager))).await.ok();
    let (health, spent) = read.map_or((None, Spent::failed("consulta interrompida")), |(h, sp)| (Some(h), sp));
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
        "spent_last_day": spent.value,
        "spent_last_day_error": spent.error,
    }))
}

/// Gasto das tarefas criadas nas últimas 24 h. A falha da leitura fica separada do zero: `value` `None`
/// com `error` diz "não deu para saber", e o app não mostra como se nada tivesse sido gasto.
struct Spent {
    value: Option<f64>,
    error: Option<String>,
}

impl Spent {
    /// Lê o banco: chame fora do runtime assíncrono.
    fn read(manager: &av_core::Manager) -> Self {
        match manager.spent_last_day() {
            Ok(value) => Self { value: Some(value), error: None },
            Err(e) => {
                tracing::warn!("gasto das últimas 24 h: {e}");
                Self::failed(&e.to_string())
            }
        }
    }

    fn failed(reason: &str) -> Self {
        Self { value: None, error: Some(reason.to_owned()) }
    }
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

/// Confere as ferramentas externas de verdade: `gh` e `az` (versão e login), o editor e a CLI do
/// ai-memory (só se ela existe: abrir o `ai-memory` fica com quem o usa).
async fn system_tools(State(s): State<AppState>) -> Json<serde_json::Value> {
    let integrations = s.integrations.check().await;
    let program = s.system.editor.first().cloned().unwrap_or_default();
    let mut editor = Binary::resolve("AV_EDITOR", Some(program), "");
    editor.source = editor_source();
    let ai_memory = Binary::resolve("AV_AI_MEMORY_BIN", crate::ai_memory::configured_bin(), "ai-memory");
    Json(json!({
        "integrations": integrations,
        "editor": {
            "command": s.system.editor.join(" "),
            "path": editor.path,
            "requested": editor.requested,
            "source": editor.source,
            "env_var": editor.env_var,
        },
        "ai_memory": ai_memory,
    }))
}

/// O editor veio de `AV_EDITOR` ou é o padrão (`code`).
fn editor_source() -> BinarySource {
    if std::env::var("AV_EDITOR").is_ok_and(|v| !v.trim().is_empty()) { BinarySource::Env } else { BinarySource::Path }
}

/// As variáveis do daemon que a aba Sistema mostra. `env_set` de `GET /api/system` diz quais estão
/// definidas (só o nome, nunca o valor): sem a variável, o valor em uso é o padrão. Ficam de fora as que
/// guardam segredo (`AV_TOKEN`, a chave dos benchmarks, que tem `benchmarks.key_source`) e as que não
/// configuram o daemon.
const PANEL_ENV: &[&str] = &[
    "AV_ADDR", "AV_DB", "AV_WORKTREES", "AV_SKILLS_DIR", "AV_PLUGINS_DIR",
    "AV_CLAUDE_BIN", "AV_CODEX_BIN", "AV_OMP_BIN", "AV_AGY_BIN", "AV_GH_BIN", "AV_AZ_BIN",
    "AV_AI_MEMORY_BIN", "AV_BWRAP_BIN", "AV_EDITOR", "AV_SHELL",
    "AV_MAX_DEPTH", "AV_MAX_SUBTASKS", "AV_MAX_TREE_TASKS", "AV_MAX_TREE_COST", "AV_MAX_DAILY_COST",
    "AV_MAX_RUNNING", "AV_RETRY_DELAY", "AV_PRUNE_DAYS", "AV_RESUME_INTERRUPTED", "AV_GITHUB_STATUS_SECS",
    "AV_LIVE_SESSIONS", "AV_LIVE_IDLE_SECS", "AV_LIVE_BACKGROUND_SECS", "AV_PERMISSION_TIMEOUT_SECS",
    "AV_BOT_RUNS_PER_HOUR", "AV_ASSISTANT_ACTIONS_PER_HOUR",
    "AV_SESSION_SCAN_SECS", "AV_SESSION_WATCH_SECS", "AV_WORK_WATCH_SECS", "AV_DOCBOT_WATCH_SECS",
    "AV_TASK_PR_WATCH_SECS", "AV_SCHEDULES",
    "AV_SERVICE_STOP_SECS", "AV_SERVICE_HEALTH_SECS", "AV_TASK_SERVICES_MAX", "AV_JDK_DIRS",
    "AV_CREDENTIAL_TTL_SECS", "AV_STDIO_IDLE_SECS", "AV_TOOL_OUTPUT_CHARS", "AV_CLAUDE_PLAN_TOOLS",
    "AV_CLAUDE_HOMES", "AV_LIMITS_DIR",
    "AV_LIVE_NARRATION_URL", "AV_LIVE_NARRATION_MODEL", "AV_JOURNAL_SPEECH_DAYS", "AV_BENCHMARKS_TTL_HOURS",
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
    pid: u32,
    /// `av` quando sobe por `av daemon`; o binário do app quando é o daemon embutido.
    executable: Option<String>,
    started_at: String,
    db_path: String,
    worktrees: String,
    mcp_url: Option<String>,
    limits: av_core::Limits,
    editor: String,
    /// `env` com `AV_EDITOR`; `path` é o padrão (`code`).
    editor_source: BinarySource,
    session_scan_secs: u64,
    session_watch_secs: u64,
    work_watch_secs: u64,
    /// Vigia do bot de documentação (`AV_DOCBOT_WATCH_SECS`): relê os PRs acompanhados pelo `gh`.
    docbot_watch_secs: u64,
    task_pr_watch_secs: u64,
    /// Relógio dos agendamentos (`AV_SCHEDULES`): desligado, nada roda sozinho na hora marcada.
    schedules_enabled: bool,
    live_narration: serde_json::Value,
    journal: serde_json::Value,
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
    skills_dir: String,
    /// Pastas extras de JDKs das sugestões de serviço (`AV_JDK_DIRS`), além dos lugares conhecidos.
    jdk_dirs: Vec<String>,
    /// Pasta dos plugins (`AV_PLUGINS_DIR` ou `plugins` ao lado do banco).
    plugins_dir: Option<String>,
    /// Sandbox dos plugins: a ferramenta e a versão, ou por que está indisponível (plugins bloqueados).
    plugin_sandbox: SandboxInfo,
    native_integrations: bool,
    /// A CLI do ai-memory pedida em `AV_AI_MEMORY_BIN`; vazio: o `ai-memory` do PATH.
    ai_memory_bin: Option<String>,
    /// O bubblewrap pedido em `AV_BWRAP_BIN` (Linux); vazio: o `bwrap` do PATH.
    bwrap_bin: Option<String>,
    claude_homes: Vec<String>,
    limits_dir: Option<String>,
    /// Gasto das últimas 24 h; `None` com `spent_last_day_error` quando a leitura falhou. O valor que
    /// acompanha a tela vem do `GET /api/health`.
    spent_last_day: Option<f64>,
    spent_last_day_error: Option<String>,
    formats: Vec<av_core::formats::FormatStats>,
    /// Quais das variáveis de [`PANEL_ENV`] estão definidas (não vazias) no ambiente do daemon.
    env_set: Vec<&'static str>,
    /// A pasta do usuário do daemon (`av_core::paths::home`): o "Copiar diagnóstico" troca por `~`.
    home: Option<String>,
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
    let manager = s.manager.clone();
    let spent = off_runtime(move || Spent::read(&manager)).await?;
    let shell = av_core::shell::Shell::current();
    Ok(Json(SystemInfo {
        version: env!("CARGO_PKG_VERSION"),
        addr: s.system.addr.to_string(),
        pid: std::process::id(),
        executable: std::env::current_exe().ok().map(|p| p.display().to_string()),
        started_at: s.system.started_at.to_rfc3339(),
        db_path: s.system.db_path.display().to_string(),
        worktrees: s.manager.worktrees_dir().display().to_string(),
        mcp_url: s.manager.orchestration_url().map(str::to_owned),
        limits: s.manager.limits(),
        editor: s.system.editor.join(" "),
        editor_source: editor_source(),
        session_scan_secs: s.system.session_scan_secs,
        session_watch_secs: s.system.session_watch_secs,
        work_watch_secs: s.work_watch.status().interval_secs,
        docbot_watch_secs: s.system.docbot_watch_secs,
        task_pr_watch_secs: s.system.task_pr_watch_secs,
        schedules_enabled: s.system.schedules,
        live_narration: s.narrator.system_settings(&s.manager).await,
        journal: s.summarizer.system_settings(&s.manager).await,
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
        skills_dir: s.manager.skills_dir().display().to_string(),
        jdk_dirs: av_core::service_profiles::jdk::configured_dirs().iter().map(|p| p.display().to_string()).collect(),
        plugins_dir: s.plugins.dir().map(|p| p.display().to_string()),
        plugin_sandbox,
        native_integrations: cfg!(windows),
        ai_memory_bin: crate::ai_memory::configured_bin(),
        bwrap_bin: std::env::var("AV_BWRAP_BIN").ok().filter(|v| !v.trim().is_empty()),
        claude_homes: s.manager.claude_homes(),
        limits_dir: s.manager.limits_dir().map(|p| p.display().to_string()),
        spent_last_day: spent.value,
        spent_last_day_error: spent.error,
        formats: s.manager.formats(),
        env_set: PANEL_ENV.iter().copied().filter(|name| std::env::var_os(name).is_some_and(|v| !v.is_empty())).collect(),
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

#[cfg(test)]
mod tests {
    use std::collections::{BTreeSet, HashMap};

    use av_core::{AgentKind, Manager, Store};
    use axum::Router;
    use axum::http::{Method, Request, header};
    use serde_json::Value;
    use tower::ServiceExt;

    use crate::{Config, TEST_TOKEN, router};

    async fn call(app: &Router, uri: &str) -> (u16, Value) {
        let req = Request::builder()
            .method(Method::GET)
            .uri(uri)
            .header(header::HOST, "127.0.0.1:7317")
            .header(header::AUTHORIZATION, format!("Bearer {TEST_TOKEN}"))
            .body(axum::body::Body::empty())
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
        // Gasto zero é um valor, não falta de dado.
        assert_eq!((health["spent_last_day"].as_f64(), &health["spent_last_day_error"]), (Some(0.0), &Value::Null));
        // Das variáveis, só nomes da lista fechada.
        let set: Vec<&str> = system["env_set"].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect();
        assert!(set.iter().all(|name| super::PANEL_ENV.contains(name)), "{set:?}");
        assert!(!super::PANEL_ENV.contains(&"AV_TOKEN") && !super::PANEL_ENV.contains(&"AV_ARTIFICIAL_ANALYSIS_API_KEY"));
    }

    #[tokio::test]
    async fn gasto_que_nao_deu_para_ler_nao_sai_como_zero() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("av.db");
        let manager = Manager::new(Store::open(&db).unwrap()).unwrap();
        // A soma do gasto lê `journal`: sem a tabela, a leitura falha.
        rusqlite::Connection::open(&db).unwrap().execute_batch("DROP TABLE journal").unwrap();
        let app = router(manager, &Config::for_tests());
        let (status, health) = call(&app, "/api/health").await;
        assert_eq!(status, 200);
        assert!(health["spent_last_day"].is_null(), "{health}");
        assert!(health["spent_last_day_error"].as_str().is_some_and(|e| e.contains("journal")), "{health}");
        assert!(health["tasks"].is_object(), "o resto da saúde continua: {health}");
        let (status, system) = call(&app, "/api/system").await;
        assert_eq!(status, 200);
        assert!(system["spent_last_day"].is_null() && system["spent_last_day_error"].is_string(), "{system}");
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

    #[test]
    fn binario_vazio_vale_o_padrao_do_path() {
        let padrao = super::Binary::resolve("AV_AI_MEMORY_BIN", Some("  ".into()), "ai-memory");
        assert_eq!((padrao.requested.as_str(), padrao.source), ("ai-memory", av_core::BinarySource::Path));
        let pedido = super::Binary::resolve("AV_AI_MEMORY_BIN", Some("/nao/existe/ai-memory".into()), "ai-memory");
        assert_eq!((pedido.requested.as_str(), pedido.source, pedido.path), ("/nao/existe/ai-memory", av_core::BinarySource::Env, None));
    }
}
