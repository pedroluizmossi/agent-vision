//! Indexação das sessões locais das CLIs: varredura, custo, uso e comunicação entre agents.

use std::collections::HashMap;

use chrono::Utc;
use uuid::Uuid;

use crate::model::{AgentKind, BusMessage, UsageRow};

use super::{Manager, ManagerError, Result, HOT_SESSION_SECS, usage_since};

/// Quantas sessões com comunicação recente `comms_pending` resolve, das mais recentes.
const PENDING_SESSIONS: usize = 200;

impl Manager {
    /// Feed de conteúdo local para a narração. O barramento público segue enviando apenas os IDs.
    pub fn subscribe_local_session_events(&self) -> tokio::sync::broadcast::Receiver<crate::sessions::LocalSessionEvent> {
        self.inner.local_session_events.subscribe()
    }

    /// Lê o que as sessões locais dos projetos ganharam desde a última passada e atualiza os limites
    /// do plano com o que elas registraram. Passadas simultâneas esperam a que está rodando.
    pub async fn scan_sessions(&self) -> Result<crate::session_stats::ScanReport> {
        let Some(homes) = self.homes() else {
            return Ok(Default::default());
        };
        let _guard = self.inner.scan_lock.lock().await;
        let projects: Vec<String> = self.inner.store.list_projects()?.into_iter().map(|p| p.path).collect();
        let mgr = self.clone();
        let (report, readings, tallies) = tokio::task::spawn_blocking(move || {
            let store = &mgr.inner.store;
            let tasks = store.task_session_ids()?;
            let (report, mut readings, tallies) = crate::session_stats::scan(store, &homes, projects, &tasks, Some(&mgr.inner.local_session_events))?;
            mgr.statusline_limits(&mut readings);
            anyhow::Ok((report, readings, tallies))
        })
        .await
        .map_err(anyhow::Error::from)??;
        self.finish_scan(&report, readings, tallies);
        Ok(report)
    }

    /// Passada curta do laço quente (`AV_SESSION_WATCH_SECS` no daemon): relê só as sessões já
    /// indexadas mexidas nos últimos [`HOT_SESSION_SECS`] (e as filhas delas) que mudaram desde a
    /// última leitura. Com uma passada rodando, não espera: devolve vazio e fica para a próxima volta.
    pub async fn scan_hot_sessions(&self) -> Result<crate::session_stats::ScanReport> {
        if self.homes().is_none() {
            return Ok(Default::default());
        }
        let Ok(_guard) = self.inner.scan_lock.try_lock() else {
            return Ok(Default::default());
        };
        let projects: Vec<String> = self.inner.store.list_projects()?.into_iter().map(|p| p.path).collect();
        let since = Utc::now().timestamp() - HOT_SESSION_SECS;
        let mgr = self.clone();
        let (report, readings, tallies) = tokio::task::spawn_blocking(move || {
            let store = &mgr.inner.store;
            let (report, mut readings, tallies) = crate::session_stats::scan_hot(
                store, &projects, since, || store.task_session_ids(), Some(&mgr.inner.local_session_events),
            )?;
            mgr.statusline_limits(&mut readings);
            anyhow::Ok((report, readings, tallies))
        })
        .await
        .map_err(anyhow::Error::from)??;
        self.finish_scan(&report, readings, tallies);
        Ok(report)
    }

    /// Fim de uma passada do indexador: limites do plano, formatos lidos e o aviso das sessões que
    /// ganharam conteúdo (nada é publicado quando nada mudou).
    fn finish_scan(
        &self,
        report: &crate::session_stats::ScanReport,
        readings: HashMap<crate::session_stats::LimitKey, crate::session_stats::LimitReading>,
        tallies: HashMap<AgentKind, crate::formats::Tally>,
    ) {
        for ((agent, account), reading) in readings {
            self.merge_limits(agent, account, reading);
        }
        for (agent, tally) in tallies {
            self.note_formats(agent, crate::formats::FormatSource::Session, tally);
        }
        if !report.changed.is_empty() {
            self.publish(BusMessage::SessionsChanged(report.changed.clone()));
        }
    }

    /// Sessões com o arquivo mexido nos últimos `minutes` minutos (ou com uma filha mexida nesse tempo),
    /// com o último modelo, o começo e as últimas linhas da conversa (lidas do fim do arquivo, só nos
    /// projetos cadastrados), e o mesmo para as filhas da janela. Faz I/O de disco: no daemon, chame
    /// por `blocking`.
    pub fn active_sessions(&self, minutes: u32) -> Result<Vec<crate::session_stats::ActiveSession>> {
        let since = Utc::now() - chrono::Duration::minutes(minutes.clamp(1, 24 * 60).into());
        let mut sessions = self.inner.store.recent_session_files(since.timestamp())?;
        let projects: Vec<String> = self.projects()?.into_iter().map(|p| p.path).collect();
        let owners = self.inner.store.session_task_ids()?;
        for session in &mut sessions {
            session.task_id = owners.get(&session.id).cloned();
            let Some(path) = session.path.as_deref() else { continue };
            if session.started_at.is_none() {
                session.started_at = crate::sessions::first_timestamp(std::path::Path::new(path), session.cwd.as_deref(), &projects);
            }
            session.recent = crate::sessions::recent_lines(
                std::path::Path::new(path),
                session.agent,
                &session.id,
                session.cwd.as_deref(),
                &projects,
            );
            for child in &mut session.children {
                let Some(path) = child.path.as_deref() else { continue };
                child.recent = crate::sessions::recent_lines(
                    std::path::Path::new(path),
                    session.agent,
                    &child.id,
                    child.cwd.as_deref(),
                    &projects,
                );
            }
        }
        Ok(sessions)
    }

    /// Tarefa do av dona de cada sessão local (a sessão da tarefa e as descendentes dela).
    pub fn session_task_ids(&self) -> Result<std::collections::HashMap<String, String>> {
        Ok(self.inner.store.session_task_ids()?)
    }

    /// Sessão indexada pelo daemon, inclusive as filhas (subagentes, teammates, workers), que a lista de
    /// sessões não mostra.
    pub fn indexed_session(&self, agent: AgentKind, id: &str) -> Result<Option<crate::store::IndexedSession>> {
        Ok(self.inner.store.indexed_session(agent, id)?)
    }

    /// Comunicação de uma sessão local: quem a criou, os subagentes dela e as mensagens trocadas.
    pub fn session_comms(&self, agent: AgentKind, id: &str) -> Result<crate::comms::CommsView> {
        Ok(crate::comms::session_view(&self.inner.store, agent, id)?)
    }

    /// Comunicação de uma tarefa do av: a tarefa que a delegou e as subtarefas.
    pub fn task_comms(&self, id: Uuid) -> Result<crate::comms::CommsView> {
        let task = self.get_task(id)?;
        let tree = self.inner.store.tree(task.root())?;
        Ok(crate::comms::task_view(&task, &tree))
    }

    /// Árvore inteira de um nó (da raiz para baixo), com o título das sessões nos nós.
    pub fn comms_tree(&self, node: &crate::comms::NodeRef) -> Result<crate::comms::CommsTree> {
        use crate::comms::NodeRef;
        match node {
            NodeRef::Task { id } => {
                let tree = self.tree(*id)?;
                crate::comms::task_tree(&tree).ok_or(ManagerError::NotFound(*id))
            }
            NodeRef::Session { agent, id } => {
                let mut tree = crate::comms::session_tree(&self.inner.store, *agent, id)?;
                for n in tree.nodes.iter_mut().filter(|n| n.label.is_none()) {
                    if let NodeRef::Session { agent, id } = &n.node {
                        n.label = self.inner.store.session_label(*agent, id)?.and_then(|(title, _)| title);
                    }
                }
                Ok(tree)
            }
        }
    }

    /// Mensagens dos últimos `days` dias que falharam, não chegaram ou chegaram e não foram lidas, da
    /// mais nova à mais velha. Cada sessão com comunicação no período é resolvida uma vez (a ligação
    /// sem chave, por texto e horário, só a resolução sabe), e o destinatário vem como nó quando é
    /// conhecido.
    pub fn comms_pending(&self, days: u32) -> Result<Vec<crate::comms::AgentMessage>> {
        use crate::comms::MessageStatus;
        let since = Utc::now() - chrono::Duration::days(days.clamp(1, 365).into());
        let mut seen = std::collections::HashSet::new();
        let mut out = Vec::new();
        for (agent, session) in self.inner.store.comms_sessions_since(since, PENDING_SESSIONS)? {
            for m in crate::comms::session_view(&self.inner.store, agent, &session)?.messages {
                let at = m.sent_at.or(m.delivered_at);
                if m.status != MessageStatus::Read && at.is_some_and(|at| at >= since) && seen.insert(m.id.clone()) {
                    out.push(m);
                }
            }
        }
        out.sort_by_key(|m| std::cmp::Reverse(m.sent_at.or(m.delivered_at)));
        Ok(out)
    }

    /// Custo de um uso das sessões: (gasto, gasto estimado, equivalente em API), pela mesma regra das
    /// tarefas ([`crate::cost::usage_cost`]). As sessões não guardam custo: ele é calculado a cada
    /// consulta com o preço atual. `prices` guarda o preço de cada modelo durante uma consulta.
    #[allow(clippy::too_many_arguments)]
    async fn session_cost(
        &self,
        prices: &mut HashMap<(AgentKind, String), Option<crate::model::ModelPrice>>,
        agent: AgentKind,
        model: &str,
        tokens: &crate::model::TokenUsage,
        cost: f64,
        has_cost: bool,
        plan: Option<&str>,
    ) -> (Option<f64>, bool, Option<f64>) {
        let reported_usd = has_cost.then_some(cost);
        let price = match reported_usd {
            Some(_) => None,
            None => {
                let key = (agent, model.to_owned());
                match prices.get(&key) {
                    Some(price) => *price,
                    None => {
                        let price = if model.is_empty() { None } else { self.model_price(agent, model).await };
                        prices.insert(key, price);
                        price
                    }
                }
            }
        };
        let subscription = self.subscription(agent, plan);
        let cost = crate::cost::usage_cost(&crate::cost::UsageInput { agent, model, tokens, reported_usd, subscription, price });
        (cost.spent, cost.estimated, cost.api_equivalent)
    }

    /// A conta do `agent` é um plano por assinatura: o Codex grava o plano (`plan`) na sessão; o Claude
    /// Code não grava, e o plano se reconhece por ter limites de plano registrados. O Oh My Pi não
    /// informa o plano, mas o custo dele é sempre o preço de lista (ver [`crate::cost`]).
    pub(super) fn subscription(&self, agent: AgentKind, plan: Option<&str>) -> bool {
        plan.is_some()
            || (agent == AgentKind::ClaudeCode && self.inner.usage_limits.lock().unwrap().keys().any(|(a, _)| *a == AgentKind::ClaudeCode))
    }

    /// Uso das sessões locais no mesmo formato do das tarefas (`source: session`).
    pub async fn session_usage(&self, days: u32, tz_offset_minutes: i32) -> Result<Vec<UsageRow>> {
        let tz = tz_offset_minutes.clamp(-14 * 60, 14 * 60);
        let since = usage_since(days, tz);
        let rows = crate::store::off_runtime(|| self.inner.store.session_usage(since, tz))?;
        let mut prices = HashMap::new();
        let mut out = Vec::with_capacity(rows.len());
        for row in rows {
            let (spent, estimated, api) = self.session_cost(&mut prices, row.agent, &row.model, &row.tokens, row.cost, row.has_cost, row.plan.as_deref()).await;
            out.push(UsageRow {
                day: row.day,
                agent: Some(row.agent),
                model: Some(row.model).filter(|m| !m.is_empty()),
                cwd: row.cwd,
                tasks: row.sessions,
                failed: 0,
                cost_usd: spent.unwrap_or(0.0),
                duration_s: row.duration_s,
                tokens_in: row.tokens.input,
                tokens_out: row.tokens.output,
                api_equivalent_usd: api.unwrap_or(0.0),
                estimated_usd: if estimated { spent.unwrap_or(0.0) } else { 0.0 },
                source: crate::model::UsageSource::Session,
                unpriced_tokens: if spent.is_none() && api.is_none() { row.tokens.input + row.tokens.output } else { 0 },
                provider: None,
            });
        }
        Ok(out)
    }

    /// Estatísticas das sessões já indexadas; `only` restringe a uma.
    pub async fn session_stats(&self, only: Option<(AgentKind, &str)>) -> Result<Vec<crate::session_stats::SessionStats>> {
        let rows = crate::store::off_runtime(|| self.inner.store.session_stat_rows(only))?;
        let mut prices = HashMap::new();
        type Entry = (crate::session_stats::SessionStats, Vec<(String, u64)>);
        let mut by_session: HashMap<(AgentKind, String), Entry> = HashMap::new();
        for row in rows {
            let (spent, estimated, api) = self.session_cost(&mut prices, row.agent, &row.model, &row.tokens, row.cost, row.has_cost, row.plan.as_deref()).await;
            let (stats, models) = by_session.entry((row.agent, row.id.clone())).or_insert_with(|| {
                (
                    crate::session_stats::SessionStats {
                        agent: row.agent,
                        id: row.id.clone(),
                        models: Vec::new(),
                        tokens: Default::default(),
                        cost_usd: None,
                        cost_estimated: false,
                        api_equivalent_usd: None,
                        plan: row.plan.clone(),
                        messages: 0,
                        tool_calls: 0,
                        tool_errors: 0,
                        first_at: None,
                        last_at: None,
                    },
                    Vec::new(),
                )
            });
            stats.tokens = stats.tokens + row.tokens;
            if let Some(usd) = spent {
                stats.cost_usd = Some(stats.cost_usd.unwrap_or(0.0) + usd);
                stats.cost_estimated |= estimated;
            }
            if let Some(usd) = api {
                stats.api_equivalent_usd = Some(stats.api_equivalent_usd.unwrap_or(0.0) + usd);
            }
            stats.messages += row.messages;
            stats.tool_calls += row.tool_calls;
            stats.tool_errors += row.tool_errors;
            stats.first_at = match (stats.first_at, row.first_at) { (Some(a), Some(b)) => Some(a.min(b)), (a, b) => a.or(b) };
            stats.last_at = match (stats.last_at, row.last_at) { (Some(a), Some(b)) => Some(a.max(b)), (a, b) => a.or(b) };
            if !row.model.is_empty() {
                models.push((row.model, row.tokens.input + row.tokens.output));
            }
        }
        let mut list: Vec<_> = by_session
            .into_values()
            .map(|(mut stats, mut models)| {
                models.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
                stats.models = models.into_iter().map(|(m, _)| m).collect();
                stats
            })
            .collect();
        list.sort_by_key(|s| std::cmp::Reverse(s.last_at));
        Ok(list)
    }
}
