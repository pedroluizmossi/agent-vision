//! O que só o daemon sabe para a lista de problemas ([`av_core::problems`], ADR 0110): plugins, logins dos serviços, editor,
//! sandbox e benchmarks.
//!
//! - **A regra não mora aqui.** Este arquivo conta o que vê, e [`av_core::problems::find`] decide o que é problema.
//! - **O que abre processo ou lê o chaveiro só roda com `check`**: o app lê a lista ao abrir, e isso não pode custar nada. Sem
//!   `check` vale a última conferência.
//! - A aba Sistema confere as mesmas CLIs por `GET /api/system/tools`, ao mesmo tempo: as duas dividem o resultado
//!   ([`ToolChecks`]).
//! - O `Manager` guarda esta porta. O hospedeiro e os benchmarks, que guardam um `Manager`, ficam em `Weak`: o ciclo nunca
//!   soltaria o banco.

use std::sync::{Arc, Weak};

use av_core::problems::{Host, HostFacts, HostReply, PluginFact, PluginState};
use av_core::providers::ToolCheck;
use av_core::{LastCheck, Manager};

use crate::AppState;
use crate::benchmarks::Benchmarks;
use crate::plugins::Registry;
use crate::plugins::host::Hosts;
use crate::plugins::providers::check_logins;
use crate::plugins::registry::{PluginInfo, PluginStatus, RuntimeState};
use crate::sandbox::{Availability, Unavailable};

/// As CLIs que guardam o login dos serviços, conferidas de verdade.
pub(crate) type ToolChecks = LastCheck<Vec<ToolCheck>>;

pub(crate) struct DaemonFacts {
    hosts: Weak<Hosts>,
    benchmarks: Weak<Benchmarks>,
    registry: Arc<Registry>,
    tools: Arc<ToolChecks>,
    outdated: LastCheck<bool>,
    editor: Vec<String>,
}

impl DaemonFacts {
    pub(crate) fn new(s: &AppState) -> Arc<Self> {
        Arc::new(Self {
            hosts: Arc::downgrade(&s.plugin_hosts),
            benchmarks: Arc::downgrade(&s.benchmarks),
            registry: s.plugins.clone(),
            tools: s.tool_checks.clone(),
            outdated: LastCheck::default(),
            editor: s.system.editor.clone(),
        })
    }

    async fn tools(&self, hosts: &Arc<Hosts>, check: bool) -> Vec<ToolCheck> {
        if check { self.tools.run(|| check_logins(hosts)).await } else { self.tools.last().unwrap_or_default() }
    }

    async fn benchmarks_stale(&self, manager: &Manager, check: bool) -> bool {
        match self.benchmarks.upgrade().filter(|_| check) {
            Some(benchmarks) => self.outdated.run(|| async move { benchmarks.outdated(manager).await }).await,
            None => self.outdated.last().unwrap_or_default(),
        }
    }
}

impl Host for DaemonFacts {
    fn facts<'a>(&'a self, manager: &'a Manager, check: bool) -> HostReply<'a> {
        Box::pin(async move {
            let Some(hosts) = self.hosts.upgrade() else { return HostFacts::default() };
            let (tools, benchmarks_stale, usage) =
                tokio::join!(self.tools(&hosts, check), self.benchmarks_stale(manager, check), hosts.usage_report());
            let (registry, manager, editor) = (self.registry.clone(), manager.clone(), self.editor.clone());
            // Pastas dos plugins, o teste do sandbox (uma vez) e o PATH: fora das threads do runtime.
            let local = tokio::task::spawn_blocking(move || HostFacts {
                plugins: registry.list(&manager).unwrap_or_default().into_iter().map(|info| plugin(&hosts, info)).collect(),
                no_sandbox: matches!((hosts.availability_fn())(), Availability::Unavailable { kind, .. } if kind != Unavailable::Unsupported),
                missing_editor: editor.first().filter(|program| which::which(program).is_err()).map(|_| editor.join(" ")),
                ..HostFacts::default()
            });
            HostFacts {
                tools,
                benchmarks_stale,
                usage: usage.ok().filter(|report| report.keep_days > 0).map(|report| report.plugins).unwrap_or_default(),
                ..local.await.unwrap_or_default()
            }
        })
    }
}

fn plugin(hosts: &Hosts, mut info: PluginInfo) -> PluginFact {
    if let Some(runtime) = hosts.runtime(&info.id) {
        info.set_runtime(&runtime);
    }
    let state = match (info.status, info.runtime) {
        (PluginStatus::Invalid, _) | (_, RuntimeState::Crashed) => PluginState::Failed,
        (PluginStatus::NeedsApproval, _) | (_, RuntimeState::Blocked) => PluginState::Blocked,
        (PluginStatus::Enabled, _) => PluginState::On,
        (PluginStatus::Disabled, _) => PluginState::Off,
    };
    let manifest = info.manifest.as_ref();
    PluginFact {
        name: manifest.map_or_else(|| info.id.clone(), |manifest| manifest.name.clone()),
        provider: manifest.and_then(|manifest| manifest.provides.as_ref()).map(|provides| provides.provider.clone()),
        id: info.id,
        state,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use av_core::{AgentKind, Manager, Store};
    use axum::http::{Request, header};
    use serde_json::Value;
    use tower::ServiceExt;

    use crate::{Config, TEST_TOKEN, router};

    #[tokio::test]
    async fn a_rota_junta_o_que_o_core_e_o_daemon_sabem_sem_abrir_processo() {
        let missing = std::env::temp_dir().join("av-problemas-sem-codex");
        let manager = Manager::with_binaries(Store::in_memory().unwrap(), HashMap::from([(AgentKind::Codex, missing.clone())])).unwrap();
        let app = router(manager, &Config { editor: vec!["av-editor-que-nao-existe".into(), "--wait".into()], ..Config::for_tests() });
        let get = Request::get("/api/problems")
            .header(header::HOST, "127.0.0.1:7317")
            .header(header::AUTHORIZATION, format!("Bearer {TEST_TOKEN}"))
            .body(axum::body::Body::empty())
            .unwrap();
        let response = app.oneshot(get).await.unwrap();
        assert_eq!(response.status(), 200);
        let report: Value = serde_json::from_slice(&axum::body::to_bytes(response.into_body(), usize::MAX).await.unwrap()).unwrap();
        let of = |kind: &str| report["problems"].as_array().unwrap().iter().find(|p| p["kind"] == kind).cloned().unwrap_or_else(|| panic!("{kind}: {report}"));
        // Do core, com o caminho que a variável pediu.
        let cli = of("cli_configured");
        assert_eq!((cli["agent"].as_str(), cli["severity"].as_str()), (Some("codex"), Some("error")));
        assert_eq!(cli["path"], missing.display().to_string());
        // Do daemon.
        assert_eq!(of("editor_missing")["command"], "av-editor-que-nao-existe --wait");
        assert_eq!(report["checked_at"], Value::Null, "ninguém pediu para conferir as CLIs");
    }
}
