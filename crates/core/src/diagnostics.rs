//! O diagnóstico de uso que dá para mandar a outra pessoa: plugins e ferramentas dos últimos dias, sem nada que diga em que o
//! usuário trabalha (ADR 0080).
//!
//! - **Só sai o que tem campo aqui.** Um dado novo na medição não aparece no diagnóstico até alguém pôr o campo.
//! - **Nome que o usuário escolheu vira um apelido:** uma conexão é `conexão 1`, as ferramentas dela são `ferramenta 1`, e um
//!   plugin de fora é `plugin 1`. O mesmo nome tem o mesmo apelido no relatório inteiro.
//! - **Domínio só sai se for o público de um plugin que vem com o app.** O de um servidor da empresa vira `domínio 1`.

use std::collections::HashMap;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::connections::{ConnectionToolUsage, ToolOutcomeCount};
use crate::plugin_usage::{PluginFailureCount, PluginHealth, PluginOriginCount, PluginProblem, PluginUsage, UsageCount, UsageKey, UsageKind, UsageOutcome};

/// O período do diagnóstico.
pub const DAYS: u32 = 7;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct Diagnostics {
    pub version: String,
    /// `linux` ou `windows`.
    pub system: String,
    pub generated_at: DateTime<Utc>,
    /// De quantos dias são as contagens das ferramentas.
    pub days: u32,
    /// Por quantos dias o uso dos plugins fica guardado; 0: desligado.
    pub keep_days: u32,
    pub plugins: Vec<PluginDiagnostic>,
    pub tools: Vec<ToolDiagnostic>,
}

/// Um plugin: o estado das últimas 24 horas e as contagens guardadas.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct PluginDiagnostic {
    pub name: String,
    pub versions: Vec<String>,
    pub health: PluginHealth,
    /// A causa, se o último pedido falhou.
    pub failing: Option<UsageOutcome>,
    pub origins: Vec<PluginOriginCount>,
    pub failures: Vec<PluginFailureCount>,
    pub limits: Vec<LimitDiagnostic>,
    pub crashes: u64,
    pub methods: Vec<CallsDiagnostic>,
    pub hosts: Vec<CallsDiagnostic>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct LimitDiagnostic {
    pub host: String,
    pub limit: u64,
    pub remaining: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct CallsDiagnostic {
    pub name: String,
    pub calls: u64,
    pub errors: u64,
    pub avg_ms: u64,
    pub max_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct ToolDiagnostic {
    pub source: String,
    pub tool: String,
    pub calls: u64,
    pub failures: Vec<ToolOutcomeCount>,
    pub avg_ms: u64,
    pub max_ms: u64,
    pub waits: bool,
    pub avg_catalog_ms: u64,
    pub avg_bytes: Option<u64>,
    pub max_bytes: Option<u64>,
    pub cut_calls: u64,
}

/// Um plugin que vem com o app e os domínios públicos dele.
pub struct Official {
    pub id: String,
    pub hosts: Vec<String>,
}

/// Um apelido por nome, na ordem em que aparecem.
#[derive(Default)]
struct Aliases(HashMap<(&'static str, String), usize>, HashMap<&'static str, usize>);

impl Aliases {
    fn of(&mut self, kind: &'static str, name: &str) -> String {
        let number = *self.0.entry((kind, name.to_owned())).or_insert_with(|| {
            let next = self.1.entry(kind).or_default();
            *next += 1;
            *next
        });
        format!("{kind} {number}")
    }

    fn plugin(&mut self, official: &[Official], id: &str) -> String {
        if official.iter().any(|o| o.id == id) { id.to_owned() } else { self.of("plugin", id) }
    }

    fn host(&mut self, official: &[Official], plugin: &str, host: &str) -> String {
        // `server` e `cli` são o serviço local de um oficial; vazio, um domínio que não estava liberado.
        let known = matches!(host, "" | "server" | "cli") || official.iter().any(|o| o.id == plugin && o.hosts.iter().any(|h| h == host));
        if known { host.to_owned() } else { self.of("domínio", host) }
    }

    fn tool(&mut self, official: &[Official], source: &str, tool: &str) -> (String, String) {
        if let Some(name) = source.strip_prefix("mcp:") {
            return (self.of("conexão", name), self.of("ferramenta", &format!("{source}\n{tool}")));
        }
        match source.strip_prefix("plugin:") {
            Some(id) if official.iter().any(|o| o.id == id) => (source.to_owned(), tool.to_owned()),
            Some(id) => (self.of("plugin", id), self.of("ferramenta", &format!("{source}\n{tool}"))),
            // As fontes do próprio daemon têm nomes fixos.
            None => (source.to_owned(), tool.to_owned()),
        }
    }
}

fn calls(rows: &[&(UsageKey, UsageCount)], mut name: impl FnMut(&str) -> String) -> Vec<CallsDiagnostic> {
    let mut found: std::collections::BTreeMap<&str, (UsageCount, u64)> = Default::default();
    for (key, count) in rows {
        let (sum, errors) = found.entry(&key.name).or_default();
        sum.add(count);
        *errors += if key.outcome.is_failure() { count.calls } else { 0 };
    }
    found.into_iter().map(|(key, (sum, errors))| CallsDiagnostic {
        name: name(key),
        calls: sum.calls,
        errors,
        avg_ms: sum.total_us / sum.calls.max(1) / 1000,
        max_ms: sum.max_us / 1000,
    }).collect()
}

/// Monta o diagnóstico. `counts`: tudo o que está guardado dos plugins de `plugins`.
pub fn build(version: &str, now: DateTime<Utc>, keep_days: u32, plugins: &[PluginUsage], counts: &[(UsageKey, UsageCount)], tools: &[ConnectionToolUsage], official: &[Official]) -> Diagnostics {
    let mut names = Aliases::default();
    let plugins = plugins.iter().map(|p| {
        let rows = |kind| counts.iter().filter(move |(k, _)| k.plugin == p.plugin && k.kind == kind).collect::<Vec<_>>();
        let mut versions: Vec<_> = counts.iter().filter(|(k, _)| k.plugin == p.plugin).map(|(k, _)| k.version.clone()).collect();
        versions.sort();
        versions.dedup();
        PluginDiagnostic {
            name: names.plugin(official, &p.plugin),
            versions,
            health: p.health,
            failing: match p.problem {
                Some(PluginProblem::Failing { outcome, .. }) => Some(outcome),
                _ => None,
            },
            origins: p.origins.clone(),
            failures: p.failures.clone(),
            limits: p.limits.iter().map(|l| LimitDiagnostic { host: names.host(official, &p.plugin, &l.host), limit: l.limit, remaining: l.remaining }).collect(),
            crashes: p.crashes,
            methods: calls(&rows(UsageKind::Request), str::to_owned),
            hosts: calls(&rows(UsageKind::Http), |host| names.host(official, &p.plugin, host)),
        }
    }).collect();
    let tools = tools.iter().map(|u| {
        let (source, tool) = names.tool(official, &u.source, &u.tool);
        ToolDiagnostic {
            source, tool, calls: u.calls, failures: u.failures.clone(), avg_ms: u.avg_ms, max_ms: u.max_ms, waits: u.waits,
            avg_catalog_ms: u.avg_catalog_ms, avg_bytes: u.avg_bytes, max_bytes: u.max_bytes, cut_calls: u.cut_calls,
        }
    }).collect();
    Diagnostics { version: version.to_owned(), system: std::env::consts::OS.to_owned(), generated_at: now, days: DAYS, keep_days, plugins, tools }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugin_usage::{Live, PluginLimit, UsageOrigin, summarize};

    #[test]
    fn nada_que_o_usuario_nomeou_sai_no_diagnostico() {
        let now = Utc::now();
        let row = |plugin: &str, kind, name: &str, outcome| (
            UsageKey { hour: 0, plugin: plugin.into(), version: "1.0".into(), kind, name: name.into(), origin: UsageOrigin::App, outcome, code: 0 },
            UsageCount { calls: 2, total_us: 9_000, max_us: 7_000, last_ms: now.timestamp_millis(), ..Default::default() },
        );
        let counts = [
            row("github", UsageKind::Request, "pulls/list", UsageOutcome::Ok),
            row("github", UsageKind::Http, "api.github.com", UsageOutcome::Ok),
            row("github", UsageKind::Http, "api.segredo.ghe.com", UsageOutcome::Login),
            row("jira-da-acme", UsageKind::Http, "acme.atlassian.net", UsageOutcome::Ok),
            row("jira-da-acme", UsageKind::Http, "", UsageOutcome::Refused),
        ];
        let limit = PluginLimit { host: "api.segredo.ghe.com".into(), resource: "grupo-acme".into(), limit: 10, remaining: 9, reset_at: None, seen_at: now };
        let of = |id: &str, limits| summarize(id, &counts.iter().filter(|(k, _)| k.plugin == id).cloned().collect::<Vec<_>>(), limits, &Live::default(), now);
        let plugins = [of("github", vec![limit]), of("jira-da-acme", vec![])];
        let used = |source: &str, tool: &str| ConnectionToolUsage {
            source: source.into(), tool: tool.into(), calls: 1, errors: 0, failures: vec![], avg_ms: 1, max_ms: 1, waits: false, avg_catalog_ms: 0,
            avg_bytes: None, max_bytes: None, cut_calls: 0, last_at: now, terminal_calls: 0,
        };
        let tools = [used("mcp:banco-acme", "consultar_acme"), used("mcp:banco-acme", "outra_acme"), used("plugin:jira-da-acme", "acme"), used("plugin:github", "issue_get"), used("orchestration", "wait")];
        let official = [Official { id: "github".into(), hosts: vec!["github.com".into(), "api.github.com".into()] }];
        let out = build("1.2.3", now, 30, &plugins, &counts, &tools, &official);

        let text = serde_json::to_string(&out).unwrap();
        assert!(!text.contains("acme") && !text.contains("segredo"), "{text}");
        let github = &out.plugins[0];
        assert_eq!((github.name.as_str(), github.health, github.failing), ("github", PluginHealth::Attention, Some(UsageOutcome::Login)));
        let hosts: Vec<_> = github.hosts.iter().map(|h| (h.name.as_str(), h.errors)).collect();
        assert_eq!(hosts, [("api.github.com", 0), (github.limits[0].host.as_str(), 2)], "o mesmo domínio tem o mesmo apelido");
        assert_eq!((github.methods[0].name.as_str(), github.methods[0].avg_ms, github.methods[0].max_ms), ("pulls/list", 4, 7));
        assert_eq!(out.plugins[1].name, "plugin 1");
        let names: Vec<_> = out.tools.iter().map(|t| (t.source.as_str(), t.tool.as_str())).collect();
        assert_eq!(names, [("conexão 1", "ferramenta 1"), ("conexão 1", "ferramenta 2"), ("plugin 1", "ferramenta 3"), ("plugin:github", "issue_get"), ("orchestration", "wait")]);
    }
}
