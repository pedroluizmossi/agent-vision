//! O que não está bem no agent-vision agora, e o que resolve (ADR 0110).
//!
//! # Regras
//!
//! - **A regra mora aqui, uma vez.** O app, a CLI (`av doctor`), o assistente e a API mostram a mesma lista. O cliente decide
//!   onde e como mostrar, nunca o que é um problema.
//! - **Puro.** [`find`] lê os fatos ([`Facts`]) e devolve a lista, os erros primeiro. Quem junta os fatos é
//!   `Manager::problems`; os que só o daemon sabe (plugins, logins dos serviços, editor) chegam pela porta [`Host`].
//! - **O que ninguém conferiu não vira problema.** Versão e login das CLIs abrem processos: sem `check`, vale o que a última
//!   conferência achou, de qualquer tela.
//! - **Faltar não é problema.** A CLI que não está na máquina pode não ser usada: só conta a que uma variável `AV_*` pediu. E sem
//!   login, só a que disse isso ela mesma; na dúvida, nada.
//! - **O conserto é uma sugestão** ([`Remedy`]). Nada aqui executa: cada cliente oferece os que sabe, pela ação que já tem e com a
//!   permissão de sempre.
//! - **A tela traduz pelo tipo** ([`ProblemKind`]). O `text` é para quem não traduz: a CLI, os agents e um script.
//! - Um problema leva nome, caminho e contagem. Nunca segredo, nem o texto de erro de uma CLI, que pode trazer qualquer coisa.

use std::future::Future;
use std::path::Path;
use std::pin::Pin;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::integrations::ProviderId;
use crate::manager::Manager;
use crate::model::{AgentInfo, AgentKind, BinarySource, FailureKind, Task};
use crate::plugin_usage::{PluginHealth, PluginProblem, PluginUsage, UsageOutcome};
use crate::providers::ToolCheck;
use crate::shell::ShellKind;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts", rename = "ProblemSeverity")]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    /// Algo está configurado errado ou não roda até alguém resolver.
    Error,
    Warning,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ProblemKind {
    /// Nenhuma CLI de agent na máquina.
    NoCli,
    /// A variável aponta para um executável que não existe.
    CliConfigured { agent: AgentKind, name: String, env: String, path: String },
    /// A CLI está instalada, mas o `--version` falha.
    CliVersion { agent: AgentKind, name: String },
    /// A CLI disse que não há login na conta que as tarefas usam por padrão.
    CliLogin { agent: AgentKind, name: String },
    /// Como `cli_configured`, na CLI que guarda o login de um serviço.
    ToolConfigured { provider: ProviderId, name: String, env: String, path: String },
    ToolLogin { provider: ProviderId, name: String },
    /// O editor do "Abrir no editor" não foi encontrado.
    EditorMissing { command: String },
    /// Falta o sandbox, e os plugins ficam bloqueados.
    Sandbox,
    PluginsFailed { plugins: Vec<String> },
    /// Esperam aprovação ou não podem rodar.
    PluginsBlocked { plugins: Vec<String> },
    /// O plugin roda, mas o que ele faz está falhando.
    PluginUsage { plugin: String, name: String, problem: PluginProblem },
    /// Ouvintes lentos perderam avisos do barramento.
    BusLagged { count: u64 },
    /// Linhas de log das CLIs que nenhum parser reconheceu.
    UnknownLines { count: u64 },
    BenchmarksStale,
    /// Falhou e ninguém reenviou. `interrupted`: parou porque o daemon parou.
    TaskFailed { task: Uuid, title: String, agent: AgentKind, cause: Option<FailureKind>, interrupted: bool },
}

/// O que um cliente pode oferecer. Quem executa é a ação que ele já tem para isso.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum RemedyAction {
    /// Rodar `command` num terminal: quem entra na conta é o usuário.
    Login,
    /// Reenviar a tarefa como está.
    Retry,
    /// Reenviar mudando o pedido ou o prazo: igual, daria no mesmo.
    EditRetry,
    /// Começar outra tarefa com um resumo desta.
    Fresh,
    /// Continuar a conversa com outro agent (ADR 0049).
    Handoff,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct Remedy {
    pub action: RemedyAction,
    /// O comando de `login`, já na conta certa.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub command: Option<String>,
}

impl Remedy {
    fn login(command: String) -> Self {
        Self { action: RemedyAction::Login, command: Some(command) }
    }

    /// O conserto em português, para a CLI e os agents.
    pub fn text(&self) -> String {
        match (self.action, &self.command) {
            (RemedyAction::Login, Some(command)) => format!("rodar `{command}` num terminal"),
            (RemedyAction::Login, None) => "entrar na conta da CLI".into(),
            (RemedyAction::Retry, _) => "reenviar a tarefa".into(),
            (RemedyAction::EditRetry, _) => "reenviar com um prazo maior ou um pedido menor".into(),
            (RemedyAction::Fresh, _) => "começar outra tarefa com um resumo desta".into(),
            (RemedyAction::Handoff, _) => "continuar a conversa com outro agent".into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct Problem {
    /// Único na lista, e o mesmo de uma leitura para a outra.
    pub id: String,
    pub severity: Severity,
    #[serde(flatten)]
    pub kind: ProblemKind,
    /// O problema em português, para quem não traduz o tipo.
    pub text: String,
    /// O que resolve, o mais indicado primeiro. Vazio: a saída está no texto.
    pub remedies: Vec<Remedy>,
}

/// A resposta de `GET /api/problems`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct ProblemReport {
    /// Os erros primeiro; as tarefas que falharam, no fim.
    pub problems: Vec<Problem>,
    /// Quando as CLIs e os logins foram conferidos. `None`: ainda não foram, e a lista não fala deles.
    pub checked_at: Option<DateTime<Utc>>,
}

/// O estado de um plugin que interessa aqui.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PluginState {
    On,
    Off,
    Failed,
    Blocked,
}

#[derive(Debug, Clone)]
pub struct PluginFact {
    pub id: String,
    pub name: String,
    pub provider: Option<ProviderId>,
    pub state: PluginState,
}

/// Os fatos que só o daemon sabe.
#[derive(Debug, Clone, Default)]
pub struct HostFacts {
    /// A última conferência das CLIs dos serviços; vazia se ninguém conferiu.
    pub tools: Vec<ToolCheck>,
    /// O comando do editor, quando ele não foi encontrado.
    pub missing_editor: Option<String>,
    /// Falta o sandbox numa plataforma que tem um.
    pub no_sandbox: bool,
    pub plugins: Vec<PluginFact>,
    /// Vazio com a medição desligada.
    pub usage: Vec<PluginUsage>,
    pub benchmarks_stale: bool,
}

pub type HostReply<'a> = Pin<Box<dyn Future<Output = HostFacts> + Send + 'a>>;

/// A porta para os fatos do daemon. O `manager` vem no pedido: **quem implementa não guarda um `Manager`**, que guarda a porta.
pub trait Host: Send + Sync {
    /// Com `check`, confere de novo o que abre processos.
    fn facts<'a>(&'a self, manager: &'a Manager, check: bool) -> HostReply<'a>;
}

/// O que se sabe agora.
#[derive(Debug, Default)]
pub struct Facts {
    pub agents: Vec<AgentInfo>,
    /// As CLIs cujo `--version` falhou.
    pub broken: Vec<AgentKind>,
    /// As CLIs sem login, com o comando para entrar.
    pub logged_out: Vec<(AgentKind, String)>,
    pub bus_lagged: u64,
    pub unknown_lines: u64,
    /// As tarefas que falharam ([`of_task`]).
    pub failed: Vec<Problem>,
    pub host: HostFacts,
}

/// Os problemas que os fatos mostram.
pub fn find(facts: &Facts) -> Vec<Problem> {
    let mut out = Vec::new();
    let host = &facts.host;
    for agent in &facts.agents {
        let name = || agent.label.clone();
        let login = facts.logged_out.iter().find(|(kind, _)| *kind == agent.kind);
        if !agent.available {
            if agent.source == Some(BinarySource::Env) {
                let (env, path) = (agent.env_var.clone().unwrap_or_default(), agent.requested.clone().unwrap_or_default());
                out.push(error(ProblemKind::CliConfigured { agent: agent.kind, name: name(), env, path }));
            }
        } else if facts.broken.contains(&agent.kind) {
            out.push(warning(ProblemKind::CliVersion { agent: agent.kind, name: name() }, Vec::new()));
        } else if let Some((_, command)) = login {
            out.push(warning(ProblemKind::CliLogin { agent: agent.kind, name: name() }, vec![Remedy::login(command.clone())]));
        }
    }
    if !facts.agents.is_empty() && facts.agents.iter().all(|agent| !agent.available) {
        out.push(error(ProblemKind::NoCli));
    }

    for tool in &host.tools {
        let (provider, name) = (tool.provider.clone(), tool.binary.clone());
        // Conferido antes de o usuário desligar o plugin: já não interessa.
        let off = host.plugins.iter().any(|plugin| plugin.provider.as_ref() == Some(&tool.provider) && plugin.state == PluginState::Off);
        if tool.source == BinarySource::Env && tool.path.is_none() {
            out.push(error(ProblemKind::ToolConfigured { provider, name, env: tool.env_var.clone(), path: tool.requested.clone() }));
        } else if tool.path.is_some() && tool.error.is_some() && !off && !tool.optional {
            // O opcional é um servidor do próprio usuário: o erro dele não é falta de login, e o uso do plugin já o acusa.
            out.push(warning(ProblemKind::ToolLogin { provider, name }, vec![Remedy::login(tool.login.clone())]));
        }
    }
    if let Some(command) = &host.missing_editor {
        out.push(warning(ProblemKind::EditorMissing { command: command.clone() }, Vec::new()));
    }

    if host.no_sandbox {
        out.push(warning(ProblemKind::Sandbox, Vec::new()));
    }
    let named = |state| host.plugins.iter().filter(|plugin| plugin.state == state).map(|plugin| plugin.name.clone()).collect::<Vec<_>>();
    let (failed, blocked) = (named(PluginState::Failed), named(PluginState::Blocked));
    if !failed.is_empty() {
        out.push(warning(ProblemKind::PluginsFailed { plugins: failed }, Vec::new()));
    }
    if !blocked.is_empty() {
        out.push(warning(ProblemKind::PluginsBlocked { plugins: blocked }, Vec::new()));
    }
    for usage in &host.usage {
        // O parado e o bloqueado já estão nas listas acima.
        let (PluginHealth::Attention, Some(problem)) = (usage.health, &usage.problem) else { continue };
        let plugin = host.plugins.iter().find(|plugin| plugin.id == usage.plugin);
        let provider = plugin.and_then(|plugin| plugin.provider.as_ref());
        // A falta de login da CLI do serviço já tem a linha dela.
        let told = matches!(problem, PluginProblem::Failing { outcome: UsageOutcome::Login, .. })
            && out.iter().any(|p| matches!(&p.kind, ProblemKind::ToolLogin { provider: of, .. } | ProblemKind::ToolConfigured { provider: of, .. } if Some(of) == provider));
        if !told {
            let name = plugin.map_or_else(|| usage.plugin.clone(), |plugin| plugin.name.clone());
            out.push(warning(ProblemKind::PluginUsage { plugin: usage.plugin.clone(), name, problem: problem.clone() }, Vec::new()));
        }
    }

    if facts.bus_lagged > 0 {
        out.push(warning(ProblemKind::BusLagged { count: facts.bus_lagged }, Vec::new()));
    }
    if facts.unknown_lines > 0 {
        out.push(warning(ProblemKind::UnknownLines { count: facts.unknown_lines }, Vec::new()));
    }
    if host.benchmarks_stale {
        out.push(warning(ProblemKind::BenchmarksStale, Vec::new()));
    }
    out.extend(facts.failed.iter().cloned());
    out.sort_by_key(|problem| problem.severity);
    out
}

/// O problema de uma tarefa que falhou; `None` nas outras. `login`: o comando para entrar na conta em que ela rodou.
pub fn of_task(task: &Task, login: impl FnOnce() -> String) -> Option<Problem> {
    if task.status != crate::TaskStatus::Failed {
        return None;
    }
    let prompt = task.spec.shown_prompt();
    let given = task.title.as_deref().map(str::trim).filter(|title| !title.is_empty()).unwrap_or(&prompt);
    let title = crate::assistant::clip(given.lines().map(str::trim).find(|line| !line.is_empty()).unwrap_or_default(), 100);
    let kind = ProblemKind::TaskFailed { task: task.id, title, agent: task.spec.agent, cause: task.failure, interrupted: task.interrupted };
    // A interrompida continua de onde parou, na conversa dela: reenviar começaria do zero.
    let actions = match task.failure {
        _ if task.interrupted => &[],
        Some(cause) => for_failure(cause),
        None => &[RemedyAction::Retry][..],
    };
    let mut login = Some(login);
    let remedies = actions.iter().filter_map(|&action| match action {
        RemedyAction::Login => login.take().map(|command| Remedy::login(command())),
        // Continuar com outro agent lê a sessão, e a de uma worktree não sai dela.
        RemedyAction::Handoff if task.session_id.is_none() || task.worktree.is_some() => None,
        action => Some(Remedy { action, command: None }),
    });
    Some(warning(kind, remedies.collect()))
}

/// O que resolve cada causa de falha, o mais indicado primeiro. O app a recebe em `app/src/bindings/remedies.json`, para o aviso da
/// tarefa não esperar uma consulta.
pub fn for_failure(cause: FailureKind) -> &'static [RemedyAction] {
    match cause {
        FailureKind::RateLimit => &[RemedyAction::Retry, RemedyAction::Handoff],
        FailureKind::Auth => &[RemedyAction::Login, RemedyAction::Retry, RemedyAction::Handoff],
        FailureKind::Network => &[RemedyAction::Retry],
        FailureKind::Context => &[RemedyAction::Fresh],
        FailureKind::Timeout => &[RemedyAction::EditRetry],
    }
}

/// A causa de uma falha e a saída, numa frase.
pub fn failure_text(cause: FailureKind) -> &'static str {
    match cause {
        FailureKind::RateLimit => "limite de uso do provedor; reenvie mais tarde ou ligue as tentativas automáticas",
        FailureKind::Auth => "a CLI não está logada; faça login nela e reenvie",
        FailureKind::Network => "o provedor não respondeu; confira a conexão e reenvie",
        FailureKind::Context => "a conversa passou do contexto do modelo; comece uma tarefa nova com um resumo",
        FailureKind::Timeout => "passou do tempo máximo; envie de novo com um prazo maior",
    }
}

/// O comando que entra na CLI. `home`: a pasta da conta, quando a CLI tem mais de uma. `shell`: onde ele vai rodar.
pub fn login_command(agent: AgentKind, home: Option<&Path>, shell: ShellKind) -> String {
    let adapter = crate::adapters::of(agent);
    let command = [&[agent.binary()], adapter.login_args()].concat().join(" ");
    let variable = home.and_then(|home| adapter.account_env(home).into_iter().find_map(|(name, value)| Some((name, value?))));
    let Some((name, value)) = variable else { return command };
    let value = value.display().to_string();
    match shell {
        ShellKind::PowerShell => format!("$env:{name}='{}'; {command}", value.replace('\'', "''")),
        ShellKind::Cmd => format!("set \"{name}={value}\" && {command}"),
        ShellKind::Posix if value.chars().all(|c| c.is_ascii_alphanumeric() || "_@%+=:,./-".contains(c)) => format!("{name}={value} {command}"),
        ShellKind::Posix => format!("{name}='{}' {command}", value.replace('\'', r"'\''")),
    }
}

fn error(kind: ProblemKind) -> Problem {
    problem(Severity::Error, kind, Vec::new())
}

fn warning(kind: ProblemKind, remedies: Vec<Remedy>) -> Problem {
    problem(Severity::Warning, kind, remedies)
}

fn problem(severity: Severity, kind: ProblemKind, remedies: Vec<Remedy>) -> Problem {
    Problem { id: kind.id(), severity, text: kind.text(), kind, remedies }
}

impl ProblemKind {
    /// O tipo e de quem ele fala: `cli_login:codex`, `sandbox`.
    fn id(&self) -> String {
        let (tag, of) = match self {
            Self::NoCli => ("no_cli", None),
            Self::CliConfigured { agent, .. } => ("cli_configured", Some(agent.as_str().to_owned())),
            Self::CliVersion { agent, .. } => ("cli_version", Some(agent.as_str().to_owned())),
            Self::CliLogin { agent, .. } => ("cli_login", Some(agent.as_str().to_owned())),
            Self::ToolConfigured { provider, .. } => ("tool_configured", Some(provider.to_string())),
            Self::ToolLogin { provider, .. } => ("tool_login", Some(provider.to_string())),
            Self::EditorMissing { .. } => ("editor_missing", None),
            Self::Sandbox => ("sandbox", None),
            Self::PluginsFailed { .. } => ("plugins_failed", None),
            Self::PluginsBlocked { .. } => ("plugins_blocked", None),
            Self::PluginUsage { plugin, .. } => ("plugin_usage", Some(plugin.clone())),
            Self::BusLagged { .. } => ("bus_lagged", None),
            Self::UnknownLines { .. } => ("unknown_lines", None),
            Self::BenchmarksStale => ("benchmarks_stale", None),
            Self::TaskFailed { task, .. } => ("task_failed", Some(task.to_string())),
        };
        of.map_or_else(|| tag.to_owned(), |of| format!("{tag}:{of}"))
    }

    fn text(&self) -> String {
        match self {
            Self::NoCli => "nenhuma CLI de agent encontrada: as tarefas não rodam".into(),
            Self::CliConfigured { name, env, path, .. } | Self::ToolConfigured { name, env, path, .. } => {
                format!("{name}: {env} aponta para {path}, que não existe; corrija a variável e reinicie o daemon")
            }
            Self::CliVersion { name, .. } => format!("{name} está instalado, mas não responde a --version"),
            Self::CliLogin { name, .. } | Self::ToolLogin { name, .. } => format!("{name} está sem login"),
            Self::EditorMissing { command } => format!("o editor do Abrir no editor ({command}) não foi encontrado"),
            Self::Sandbox => "o sandbox dos plugins está indisponível: eles ficam bloqueados".into(),
            Self::PluginsFailed { plugins } => format!("com falha nos plugins: {}", plugins.join(", ")),
            Self::PluginsBlocked { plugins } => format!("plugins bloqueados: {}", plugins.join(", ")),
            Self::PluginUsage { name, problem, .. } => format!("{name}: {}", plugin_text(problem)),
            Self::BusLagged { count } => format!("atualizações perdidas por ouvintes lentos: {count}"),
            Self::UnknownLines { count } => format!("linhas de log que nenhum parser reconheceu: {count}; uma CLI pode ter mudado o formato"),
            Self::BenchmarksStale => "o cache dos benchmarks está desatualizado".into(),
            Self::TaskFailed { title, interrupted: true, .. } => format!("a tarefa \"{title}\" parou com o daemon; continue na conversa dela"),
            Self::TaskFailed { title, cause: Some(cause), .. } => format!("a tarefa \"{title}\" falhou: {}", failure_text(*cause)),
            Self::TaskFailed { title, .. } => format!("a tarefa \"{title}\" falhou"),
        }
    }
}

fn plugin_text(problem: &PluginProblem) -> String {
    match problem {
        PluginProblem::Failing { outcome, .. } => match outcome {
            UsageOutcome::Login => "o login não existe ou foi recusado",
            UsageOutcome::Forbidden => "o serviço negou o acesso, porque a conta não tem permissão",
            UsageOutcome::RateLimited => "o limite da API acabou",
            UsageOutcome::Network => "não deu para falar com o serviço; confira a rede ou a VPN",
            UsageOutcome::Timeout => "o serviço demorou demais para responder",
            UsageOutcome::Crashed => "o plugin fechou no meio de um pedido",
            UsageOutcome::Refused => "o agent-vision barrou o pedido; confira os acessos e o log do plugin",
            _ => "o serviço respondeu com erro",
        }
        .into(),
        PluginProblem::LimitLow { .. } => "o limite da API está quase no fim".into(),
        PluginProblem::Unstable { crashes } => format!("o plugin caiu {crashes} vezes nas últimas 24 horas"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn cli(kind: AgentKind, source: BinarySource, path: Option<&str>) -> AgentInfo {
        AgentInfo {
            kind,
            label: kind.label().into(),
            binary: kind.binary().into(),
            requested: Some(if source == BinarySource::Env { "/opt/cli".into() } else { kind.binary().into() }),
            source: Some(source),
            env_var: Some(format!("AV_{}_BIN", kind.binary().to_uppercase())),
            path: path.map(Into::into),
            available: path.is_some(),
            features: Vec::new(),
            accounts: Vec::new(),
        }
    }

    fn tool(provider: &str, source: BinarySource, path: Option<&str>, error: Option<&str>) -> ToolCheck {
        ToolCheck {
            provider: provider.parse().unwrap(),
            name: provider.into(),
            binary: format!("{provider}-cli"),
            requested: "/opt/tool".into(),
            source,
            env_var: "AV_TOOL_BIN".into(),
            login: format!("{provider}-cli auth login"),
            path: path.map(Into::into),
            version: None,
            account: Some("ana-secreta".into()),
            error: error.map(Into::into),
            optional: false,
        }
    }

    fn plugin(id: &str, provider: Option<&str>, state: PluginState) -> PluginFact {
        PluginFact { id: id.into(), name: format!("Plugin {id}"), provider: provider.map(|p| p.parse().unwrap()), state }
    }

    fn usage(plugin: &str, health: PluginHealth, problem: PluginProblem) -> PluginUsage {
        serde_json::from_value(json!({
            "plugin": plugin, "health": health, "problem": problem, "limits": [], "requests": 1, "http_requests": 1,
            "origins": [], "failures": [], "crashes": 0, "paused_until": null,
        }))
        .unwrap()
    }

    fn failing(outcome: UsageOutcome) -> PluginProblem {
        PluginProblem::Failing { outcome, host: None, at: Utc::now() }
    }

    fn ids(facts: &Facts) -> Vec<String> {
        find(facts).into_iter().map(|p| p.id).collect()
    }

    fn failed(failure: Option<FailureKind>, session: Option<&str>) -> Task {
        serde_json::from_value(json!({
            "id": Uuid::nil(), "agent": "codex", "prompt": "\n  Conferir a loja\ndepois o resto", "cwd": "/p", "autonomy": "full",
            "status": "failed", "failure": failure, "session_id": session, "created_at": Utc::now(), "started_at": null,
            "finished_at": null, "exit_code": 1, "cost_usd": null, "summary": "segredo no erro", "retry_of": null,
        }))
        .unwrap()
    }

    #[test]
    fn os_erros_vem_primeiro_e_a_cli_que_falta_nao_e_problema() {
        let facts = Facts {
            agents: vec![
                cli(AgentKind::ClaudeCode, BinarySource::Path, Some("/bin/claude")),
                cli(AgentKind::Codex, BinarySource::Env, None),
                cli(AgentKind::Omp, BinarySource::Path, Some("/bin/omp")),
                // Não está na máquina, e ninguém pediu: não aparece.
                cli(AgentKind::Agy, BinarySource::Path, None),
            ],
            broken: vec![AgentKind::Omp],
            logged_out: vec![(AgentKind::ClaudeCode, "claude auth login".into())],
            bus_lagged: 2,
            unknown_lines: 1,
            failed: vec![of_task(&failed(None, None), String::new).unwrap()],
            host: HostFacts {
                tools: vec![tool("azure_devops", BinarySource::Env, None, None), tool("github", BinarySource::Path, Some("/bin/gh"), Some("sem login"))],
                missing_editor: Some("code".into()),
                no_sandbox: true,
                plugins: vec![plugin("a", None, PluginState::On), plugin("b", None, PluginState::Failed), plugin("c", None, PluginState::Blocked)],
                usage: Vec::new(),
                benchmarks_stale: true,
            },
        };
        assert_eq!(ids(&facts), [
            "cli_configured:codex", "tool_configured:azure_devops",
            "cli_login:claude_code", "cli_version:omp", "tool_login:github", "editor_missing", "sandbox", "plugins_failed", "plugins_blocked",
            "bus_lagged", "unknown_lines", "benchmarks_stale", "task_failed:00000000-0000-0000-0000-000000000000",
        ]);
        let found = find(&facts);
        assert!(found[0].text.contains("/opt/cli") && found[0].severity == Severity::Error, "{:?}", found[0]);
        assert_eq!(found[2].remedies, [Remedy::login("claude auth login".into())]);
        assert_eq!(found[4].remedies, [Remedy::login("github-cli auth login".into())]);
        // A conta e o texto de erro ficam de fora.
        let sent = serde_json::to_string(&found).unwrap();
        assert!(!sent.contains("ana-secreta") && !sent.contains("segredo no erro"), "{sent}");
        assert_eq!(ids(&Facts::default()), Vec::<String>::new(), "sem fatos, nada a dizer");
        // Nenhuma CLI na máquina é um erro, e um só.
        let none = Facts { agents: vec![cli(AgentKind::Codex, BinarySource::Path, None)], ..Facts::default() };
        assert_eq!(ids(&none), ["no_cli"]);
    }

    #[test]
    fn plugin_desligado_nao_cobra_login_e_o_mesmo_problema_nao_aparece_duas_vezes() {
        let with = |state, usage| Facts {
            host: HostFacts {
                tools: vec![tool("github", BinarySource::Path, Some("/bin/gh"), Some("sem login"))],
                plugins: vec![plugin("gh", Some("github"), state)],
                usage,
                ..HostFacts::default()
            },
            ..Facts::default()
        };
        assert_eq!(ids(&with(PluginState::Off, Vec::new())), Vec::<String>::new());
        assert_eq!(ids(&with(PluginState::On, vec![usage("gh", PluginHealth::Attention, failing(UsageOutcome::Login))])), ["tool_login:github"]);
        // Outra causa é outro problema.
        assert_eq!(ids(&with(PluginState::On, vec![usage("gh", PluginHealth::Attention, failing(UsageOutcome::Network))])), ["tool_login:github", "plugin_usage:gh"]);
        // O parado já está na lista dos que falharam.
        assert_eq!(ids(&with(PluginState::On, vec![usage("gh", PluginHealth::Stopped, failing(UsageOutcome::Crashed))])), ["tool_login:github"]);
        let unstable = find(&with(PluginState::Off, vec![usage("gh", PluginHealth::Attention, PluginProblem::Unstable { crashes: 4 })]));
        assert_eq!(unstable[0].text, "Plugin gh: o plugin caiu 4 vezes nas últimas 24 horas");
    }

    #[test]
    fn cada_causa_de_falha_traz_o_que_resolve() {
        let actions = |task: &Task| of_task(task, || "codex login".into()).unwrap().remedies.into_iter().map(|r| r.action).collect::<Vec<_>>();
        use RemedyAction::*;
        assert_eq!(actions(&failed(Some(FailureKind::Auth), Some("s"))), [Login, Retry, Handoff]);
        // Sem sessão, ou numa worktree, não há o que continuar noutro agent.
        assert_eq!(actions(&failed(Some(FailureKind::RateLimit), None)), [Retry]);
        assert_eq!(actions(&failed(Some(FailureKind::Timeout), Some("s"))), [EditRetry]);
        assert_eq!(actions(&failed(Some(FailureKind::Context), Some("s"))), [Fresh]);
        assert_eq!(actions(&failed(None, Some("s"))), [Retry]);
        let auth = of_task(&failed(Some(FailureKind::Auth), None), || "codex login".into()).unwrap();
        assert_eq!(auth.text, "a tarefa \"Conferir a loja\" falhou: a CLI não está logada; faça login nela e reenvie");
        assert_eq!(auth.remedies[0].text(), "rodar `codex login` num terminal");
        // A que parou com o daemon continua na conversa.
        let stopped = Task { interrupted: true, ..failed(None, Some("s")) };
        assert_eq!(of_task(&stopped, String::new).unwrap().remedies, []);
        assert_eq!(of_task(&Task { status: crate::TaskStatus::Completed, ..failed(None, None) }, String::new), None);
    }

    #[test]
    fn o_login_vai_na_conta_certa_e_na_sintaxe_do_shell() {
        let login = |home: Option<&str>, shell| login_command(AgentKind::ClaudeCode, home.map(Path::new), shell);
        assert_eq!(login(None, ShellKind::Posix), "claude auth login");
        assert_eq!(login(Some("/home/ana/.claude-work"), ShellKind::Posix), "CLAUDE_CONFIG_DIR=/home/ana/.claude-work claude auth login");
        assert_eq!(login(Some("/home/ana/minha pasta/d'avila"), ShellKind::Posix), r"CLAUDE_CONFIG_DIR='/home/ana/minha pasta/d'\''avila' claude auth login");
        assert_eq!(login(Some(r"C:\Users\d'avila\.claude-work"), ShellKind::PowerShell), r"$env:CLAUDE_CONFIG_DIR='C:\Users\d''avila\.claude-work'; claude auth login");
        assert_eq!(login(Some(r"C:\Ana\.claude-work"), ShellKind::Cmd), "set \"CLAUDE_CONFIG_DIR=C:\\Ana\\.claude-work\" && claude auth login");
        // A pasta padrão vai sem a variável.
        if let Some(home) = crate::paths::home() {
            assert_eq!(login_command(AgentKind::ClaudeCode, Some(&home.join(".claude")), ShellKind::Posix), "claude auth login");
        }
        assert_eq!(login_command(AgentKind::Codex, Some(Path::new("/x")), ShellKind::Posix), "codex login");
    }

    #[test]
    fn o_problema_vai_e_volta_no_json() {
        let sent = of_task(&failed(Some(FailureKind::Auth), Some("s")), || "codex login".into()).unwrap();
        let text = serde_json::to_value(&sent).unwrap();
        assert_eq!((&text["kind"], &text["cause"]), (&json!("task_failed"), &json!("auth")));
        assert_eq!(serde_json::from_value::<Problem>(text).unwrap(), sent);
    }

    /// O que o app usa sem perguntar ao daemon: `cargo bindings` grava, e o `cargo test` confere.
    #[test]
    fn consertos_do_app_core_ts_em_dia() {
        let failures = [FailureKind::RateLimit, FailureKind::Auth, FailureKind::Network, FailureKind::Context, FailureKind::Timeout];
        let named = |kind: FailureKind| (json!(kind).as_str().unwrap().to_owned(), json!(for_failure(kind)));
        let table = json!({
            "failures": failures.into_iter().map(named).collect::<serde_json::Map<_, _>>(),
            "login": AgentKind::ALL.iter().map(|&kind| (kind.as_str().to_owned(), json!(login_command(kind, None, ShellKind::Posix)))).collect::<serde_json::Map<_, _>>(),
        });
        let wanted = format!("{}\n", serde_json::to_string_pretty(&table).unwrap());
        let root = std::env::var_os("CARGO_MANIFEST_DIR").expect("rode pelo cargo");
        let file = Path::new(&root).join("../../app/src/bindings/remedies.json");
        if std::env::var_os("CORE_TS_UPDATE").is_some() {
            std::fs::write(&file, &wanted).unwrap();
        }
        let current = std::fs::read_to_string(&file).unwrap_or_default().replace("\r\n", "\n");
        assert!(current == wanted, "app/src/bindings/remedies.json está desatualizado: rode `cargo bindings` e commite");
    }
}
