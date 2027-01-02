//! Indexação das sessões locais das CLIs: varredura, custo, uso e comunicação entre agents.

use std::collections::HashMap;
use std::path::Path;

use chrono::{DateTime, TimeDelta, Utc};
use uuid::Uuid;

use crate::cli_hooks::{self, SessionHook, SessionSignal};
use crate::model::{AgentKind, BusMessage, SessionRef, UsageRow};
use crate::session_stats::{ActiveSession, SessionPhase};

use super::{Manager, ManagerError, Result, HOT_SESSION_SECS, usage_since};

/// Quantas sessões com comunicação recente `comms_pending` resolve, das mais recentes.
const PENDING_SESSIONS: usize = 200;
/// Quantas pastas o assistente de configuração sugere.
const SESSION_FOLDERS: usize = 12;

// Um fechamento abrupto pode não emitir SessionEnd. A observação expira e o índice volta a valer.
const LIFECYCLE_TTL: TimeDelta = TimeDelta::minutes(30);
/// Folga entre o sinal e a última gravação do turno no histórico, que chega perto dele.
const WAITING_SLACK: TimeDelta = TimeDelta::seconds(5);
const LIFECYCLE_LIMIT: usize = 512;

#[derive(Clone)]
pub(super) struct SessionLifecycle {
    cwd: String,
    started: Option<DateTime<Utc>>,
    at: DateTime<Utc>,
    phase: SessionPhase,
    /// Subagents em segundo plano contados no `stop`; só vale em [`SessionPhase::Background`].
    background: u32,
}

impl SessionLifecycle {
    /// O estado que o sinal ainda sustenta. O sinal do turno seguinte pode se perder (daemon fora do ar, o
    /// hook desiste e não repete): se o histórico (da sessão ou de uma filha, `written`) andou
    /// depois do sinal, ela não está mais esperando, e sem outro sinal não há estado.
    ///
    /// Com subagents em segundo plano é normal o histórico das filhas andar, então ali `written` é só a
    /// última resposta da própria sessão (ver [`Manager::signal_written`]): um turno novo dela é que
    /// invalida a contagem.
    fn phase_after(&self, written: Option<DateTime<Utc>>) -> Option<SessionPhase> {
        let stale = matches!(self.phase, SessionPhase::Waiting | SessionPhase::Background) && written.is_some_and(|at| at > self.at + WAITING_SLACK);
        (!stale).then_some(self.phase)
    }
}

fn known_project(cwd: &Path, projects: &[String]) -> bool {
    cwd.is_absolute() && projects.iter().any(|root| crate::paths::path_within(cwd, Path::new(root)))
}

impl Manager {
    /// Pastas onde as CLIs têm sessões e que ainda não são projetos, para o assistente sugerir. Só o
    /// caminho, as CLIs e a data ([`crate::sessions::session_folders`]); fora as worktrees, onde rodam as
    /// tarefas isoladas, e a pasta temporária. Faz I/O de disco.
    pub fn session_folders(&self) -> Result<Vec<crate::sessions::SessionFolder>> {
        let Some(homes) = self.homes() else { return Ok(Vec::new()) };
        let mut skip: Vec<String> = self.projects()?.into_iter().map(|p| p.path).collect();
        skip.push(self.worktrees_dir().display().to_string());
        skip.push(std::env::temp_dir().display().to_string());
        let home = crate::paths::home();
        Ok(crate::sessions::session_folders(&homes, &skip, home.as_deref(), SESSION_FOLDERS))
    }

    /// O sinal passou de [`LIFECYCLE_TTL`]. Com subagents em segundo plano, o prazo conta da última gravação
    /// de uma filha: um subagent longo que segue gravando mantém o estado, e com tudo quieto ele expira.
    fn signal_expired(&self, key: &SessionRef, entry: &SessionLifecycle, now: DateTime<Utc>) -> bool {
        let limit = now - LIFECYCLE_TTL;
        if entry.at >= limit {
            return false;
        }
        entry.phase != SessionPhase::Background
            || !self.inner.store.session_children_written_at(key.agent, &key.id).is_ok_and(|at| at >= Some(limit))
    }

    /// O horário do histórico que [`SessionLifecycle::phase_after`] compara com o sinal: `files`, o dos
    /// arquivos da sessão e das filhas, ou, em segundo plano, só a última resposta da própria sessão.
    fn signal_written(&self, key: &SessionRef, entry: &SessionLifecycle, files: Option<DateTime<Utc>>) -> Result<Option<DateTime<Utc>>> {
        if entry.phase != SessionPhase::Background {
            return Ok(files);
        }
        Ok(self.inner.store.session_answered_at(key.agent, &key.id)?)
    }

    /// Instala ou tira os hooks da CLI (na conta `account` do Claude Code) e devolve o estado lido da
    /// configuração.
    pub fn set_session_hooks(
        &self,
        agent: AgentKind,
        account: Option<&str>,
        target: Option<(&Path, &str, &Path)>,
    ) -> Result<Vec<crate::cli_link::CliLink>> {
        let mut lifecycle = self.inner.session_lifecycle.lock().unwrap();
        cli_hooks::set(&self.link_places(agent, account)?, agent, target).map_err(|e| ManagerError::Invalid(format!("{e:#}")))?;
        // Sem hooks em conta nenhuma, as observações da CLI deixam de valer.
        let changed = if target.is_none() && !self.session_hooks_installed(agent)? {
            let changed = lifecycle.keys().filter(|key| key.agent == agent).cloned().collect::<Vec<_>>();
            for key in &changed {
                lifecycle.remove(key);
            }
            changed
        } else {
            Vec::new()
        };
        drop(lifecycle);
        if !changed.is_empty() {
            self.publish(BusMessage::SessionsChanged(changed));
        }
        self.cli_links()
    }

    /// Os hooks da CLI estão em alguma conta (o sinal não diz de qual conta do Claude Code veio). Roda a cada
    /// sinal: para na primeira conta com hooks, e as outras CLIs têm um arquivo só.
    fn session_hooks_installed(&self, agent: AgentKind) -> Result<bool> {
        let all = self.all_link_places()?;
        let accounts = if agent == AgentKind::ClaudeCode { &all[..] } else { &all[..1] };
        Ok(accounts.iter().any(|places| cli_hooks::installed(places, agent)))
    }

    /// Atualiza só o estado transitório. Nenhum conteúdo da sessão vem do hook.
    pub fn observe_session_hook(&self, signal: SessionSignal) -> Result<()> {
        let SessionSignal { agent, event, session_id, cwd, background_subagents } = signal;
        if session_id.is_empty() || session_id.len() > 128
            || !session_id.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
            || cwd.len() > 4096 || !Path::new(&cwd).is_absolute()
        {
            return Err(ManagerError::Invalid("sessão ou diretório do hook inválido".into()));
        }
        let Ok(cwd) = crate::paths::canonicalize(&cwd) else { return Ok(()) };
        let projects = self.projects()?.into_iter().map(|p| p.path).collect::<Vec<_>>();
        if !known_project(&cwd, &projects) {
            return Ok(());
        }
        let key = SessionRef { agent, id: session_id, root: None };
        let now = Utc::now();
        let mut lifecycle = self.inner.session_lifecycle.lock().unwrap();
        if !self.session_hooks_installed(agent)? {
            return Ok(());
        }
        lifecycle.retain(|key, entry| !self.signal_expired(key, entry, now));
        if lifecycle.len() >= LIFECYCLE_LIMIT && !lifecycle.contains_key(&key)
            && let Some(oldest) = lifecycle.iter().min_by_key(|(_, entry)| entry.at).map(|(key, _)| key.clone())
        {
            lifecycle.remove(&oldest);
        }
        let started = match event {
            SessionHook::Start => Some(now),
            _ => lifecycle.get(&key).and_then(|entry| entry.started),
        };
        let background = match event {
            SessionHook::Stop => background_subagents.unwrap_or(0).min(cli_hooks::BACKGROUND_LIMIT),
            _ => 0,
        };
        let phase = match event {
            SessionHook::Stop if background > 0 => SessionPhase::Background,
            SessionHook::Start | SessionHook::Stop => SessionPhase::Waiting,
            SessionHook::Prompt => SessionPhase::Running,
            SessionHook::End => SessionPhase::Ended,
        };
        lifecycle.insert(key.clone(), SessionLifecycle { cwd: cwd.to_string_lossy().into_owned(), started, at: now, phase, background });
        drop(lifecycle);
        self.publish(BusMessage::SessionsChanged(vec![key]));
        Ok(())
    }

    /// Lê o que as sessões locais dos projetos ganharam desde a última passada e atualiza os limites
    /// do plano com o que elas registraram. Passadas simultâneas esperam a que está rodando.
    pub async fn scan_sessions(&self) -> Result<crate::session_stats::ScanReport> {
        let Some(homes) = self.homes() else {
            return Ok(Default::default());
        };
        let _guard = self.inner.scan_lock.lock().await;
        let projects: Vec<String> = self.inner.store.list_projects()?.into_iter().map(|p| p.path).collect();
        let mut pricing = self.session_pricing()?;
        pricing.catalog = self.models(AgentKind::Omp, None, false).await.unwrap_or_default();
        let mgr = self.clone();
        let (report, readings, tallies) = tokio::task::spawn_blocking(move || {
            let store = &mgr.inner.store;
            let tasks = store.task_session_ids()?;
            let (report, mut readings, tallies) = crate::session_stats::scan_priced(store, &homes, projects, &tasks, &pricing)?;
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
        let mut pricing = self.session_pricing()?;
        pricing.catalog = self.cached_models(AgentKind::Omp, None);
        let mgr = self.clone();
        let (report, readings, tallies) = tokio::task::spawn_blocking(move || {
            let store = &mgr.inner.store;
            let (report, mut readings, tallies) = crate::session_stats::scan_hot_priced(
                store, &projects, since, || store.task_session_ids(), &pricing,
            )?;
            mgr.statusline_limits(&mut readings);
            anyhow::Ok((report, readings, tallies))
        })
        .await
        .map_err(anyhow::Error::from)??;
        self.finish_scan(&report, readings, tallies);
        Ok(report)
    }

    /// Congela a tarifa disponível para a coleta; consultas de histórico não abrem uma CLI.
    fn session_pricing(&self) -> Result<crate::store::SessionPricing> {
        let mut pricing = crate::store::off_runtime(|| self.inner.store.history_session_pricing())?;
        pricing.claude_subscription = self.subscription(AgentKind::ClaudeCode, None);
        pricing.agy_subscription = self.subscription(AgentKind::Agy, None);
        Ok(pricing)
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

    /// Sessões observadas pelos hooks ou com o arquivo mexido nos últimos `minutes` minutos,
    /// com o último modelo, o começo e as últimas linhas da conversa (lidas do fim do arquivo, só nos
    /// projetos cadastrados), e o mesmo para as filhas da janela. Faz I/O de disco: no daemon, chame
    /// por `blocking`.
    pub fn active_sessions(&self, minutes: u32) -> Result<Vec<ActiveSession>> {
        let now = Utc::now();
        let since = now - TimeDelta::minutes(minutes.clamp(1, 24 * 60).into());
        let mut sessions = self.inner.store.recent_session_files(since.timestamp())?;
        let projects: Vec<String> = self.projects()?.into_iter().map(|p| p.path).collect();
        let owners = self.inner.store.session_task_ids()?;
        let mut lifecycle = {
            let mut cache = self.inner.session_lifecycle.lock().unwrap();
            cache.retain(|key, entry| known_project(Path::new(&entry.cwd), &projects) && !self.signal_expired(key, entry, now));
            cache.clone()
        };
        for session in &mut sessions {
            let key = SessionRef { agent: session.agent, id: session.id.clone(), root: None };
            if let Some(entry) = lifecycle.remove(&key) {
                // Aqui `last_event_at` ainda é só o dos arquivos, da sessão e das filhas.
                session.phase = entry.phase_after(self.signal_written(&key, &entry, Some(session.last_event_at))?);
                session.background_subagents = (session.phase == Some(SessionPhase::Background)).then_some(entry.background);
                session.last_event_at = session.last_event_at.max(entry.at);
                session.started_at = session.started_at.or(entry.started);
            }
        }
        // Fora da janela, o histórico pode ter andado depois do sinal (que vale por mais tempo que ela).
        let oldest = lifecycle.values().filter(|entry| entry.phase == SessionPhase::Waiting).map(|entry| entry.at).min();
        let written: HashMap<_, _> = match oldest {
            Some(at) => self.inner.store.recent_session_files(at.timestamp())?
                .into_iter().map(|s| (SessionRef { agent: s.agent, id: s.id, root: None }, s.last_event_at)).collect(),
            None => HashMap::new(),
        };
        for (key, entry) in lifecycle {
            // Sem estado e fora da janela, não é uma sessão ativa.
            if entry.phase_after(self.signal_written(&key, &entry, written.get(&key).copied())?).is_none() {
                continue;
            }
            if entry.phase == SessionPhase::Ended && entry.at < since {
                continue;
            }
            let indexed = self.inner.store.indexed_session(key.agent, &key.id)?;
            if indexed.as_ref().is_some_and(|session| session.parent.is_some()) {
                continue;
            }
            let (path, title) = indexed.map_or((None, None), |session| (Some(session.path), session.title));
            sessions.push(ActiveSession {
                desktop: None,
                agent: key.agent, id: key.id, cwd: Some(entry.cwd), title,
                last_event_at: entry.at, phase: Some(entry.phase), started_at: entry.started,
                background_subagents: (entry.phase == SessionPhase::Background).then_some(entry.background),
                model: None, recent: Vec::new(), task_id: None, children: Vec::new(), path,
            });
        }
        sessions.sort_by_key(|session| std::cmp::Reverse(session.last_event_at));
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

    /// Dá às mensagens de uma sessão a origem que o log tem, quando ela é de uma tarefa: o arquivo da CLI não sabe quem pediu.
    pub fn origins_of_task_session(&self, id: &str, events: &mut [crate::sessions::ConversationEvent]) -> Result<()> {
        if let Some(task) = self.inner.store.session_task_ids()?.get(id) {
            crate::sessions::origins_from_log(events, self.inner.store.asked_in(task)?);
        }
        Ok(())
    }

    /// Sessão indexada pelo daemon, inclusive as filhas (subagentes, teammates, workers), que a lista de
    /// sessões não mostra.
    pub fn indexed_session(&self, agent: AgentKind, id: &str) -> Result<Option<crate::store::IndexedSession>> {
        Ok(self.inner.store.indexed_session(agent, id)?)
    }

    /// Comunicação de uma sessão local: quem a criou, os subagentes dela e as mensagens trocadas.
    pub fn session_comms(&self, agent: AgentKind, id: &str) -> Result<crate::comms::CommsView> {
        let mut view = crate::comms::session_view(&self.inner.store, agent, id)?;
        if !view.messages.is_empty() {
            crate::comms::own_by_tasks(&mut view.messages, &self.inner.store.session_task_ids()?);
        }
        Ok(view)
    }

    /// O que as sessões destas tarefas trocaram com outras sessões e conversas (o `SendMessage` do Claude Code). Entre duas
    /// delas, a mensagem vem uma vez.
    fn peer_messages(&self, tasks: &[crate::model::Task]) -> Result<Vec<crate::comms::AgentMessage>> {
        let mut seen = std::collections::HashSet::new();
        let mut out = Vec::new();
        for task in tasks.iter().filter(|t| t.spec.agent == AgentKind::ClaudeCode) {
            let Some(session) = &task.session_id else { continue };
            // Duas tarefas podem ter continuado a mesma sessão.
            if seen.insert(session.clone()) {
                out.extend(crate::comms::session_view(&self.inner.store, task.spec.agent, session)?.messages);
            }
        }
        out.retain(|m| seen.insert(m.id.clone()));
        if !out.is_empty() {
            crate::comms::own_by_tasks(&mut out, &self.inner.store.session_task_ids()?);
        }
        Ok(out)
    }

    /// Comunicação de uma tarefa do av: a tarefa que a delegou, as subtarefas e os subagentes da CLI.
    pub fn task_comms(&self, id: Uuid) -> Result<crate::comms::CommsView> {
        let task = self.get_task(id)?;
        let tree = self.inner.store.tree(task.root())?;
        let mut messages = self.delivery_messages(&tree)?;
        messages.extend(self.peer_messages(std::slice::from_ref(&task))?);
        let mut view = crate::comms::task_view(&task, &tree, messages);
        crate::comms::add_subagents(&mut view, task.spec.agent, &self.cli_subagents(id)?);
        Ok(view)
    }

    /// O que as tarefas da árvore disseram umas às outras (entregas, instruções, relatórios e avisos) e ao usuário.
    fn delivery_messages(&self, tree: &[crate::model::Task]) -> Result<Vec<crate::comms::AgentMessage>> {
        let (events, deliveries) = self.inner.store.delivery_log(tree)?;
        let delivered = crate::comms::delivery_messages(tree, &events, &deliveries);
        let (turns, notes) = self.inner.store.invocation_log(tree)?;
        let invoked = crate::comms::invocation_messages(&turns, &deliveries, &notes);
        let mut messages = crate::comms::merge_task_messages(delivered, invoked);
        messages.extend(crate::comms::user_messages(&turns, &deliveries));
        // O que saiu daqui para outra árvore aparece nas duas, com o mesmo id.
        for event in self.inner.store.authored_elsewhere(tree)? {
            let to_name = self.inner.store.get_task(event.task_id)?.map(|task| crate::comms::task_label(&task));
            messages.extend(crate::comms::authored_message(&event).map(|message| crate::comms::AgentMessage { to_name, ..message }));
        }
        messages.sort_by_key(|m| m.sent_at);
        Ok(messages)
    }

    /// As revisões entre tarefas da árvore que já têm veredito.
    fn comms_reviews(&self, tree: &[crate::model::Task]) -> Result<Vec<crate::comms::CommsReview>> {
        let mut out = Vec::new();
        for reviewer in tree {
            let Some(task) = Self::reviewed_task(reviewer).filter(|id| *id != reviewer.id && tree.iter().any(|t| t.id == *id)) else { continue };
            if !Self::uses_review_form(reviewer) {
                continue;
            }
            if let (Some(approved), form) = self.review_verdict(reviewer)? {
                out.push(crate::comms::CommsReview { reviewer: reviewer.id, task, approved, findings: form.map_or(0, |f| f.findings.len()) });
            }
        }
        Ok(out)
    }

    /// Árvore inteira de um nó (da raiz para baixo), com o título das sessões nos nós.
    pub fn comms_tree(&self, node: &crate::comms::NodeRef) -> Result<crate::comms::CommsTree> {
        use crate::comms::NodeRef;
        match node {
            NodeRef::Task { id } => {
                let tasks = self.tree(*id)?;
                let mut messages = self.delivery_messages(&tasks)?;
                messages.extend(self.peer_messages(&tasks)?);
                messages.sort_by_key(|m| m.sent_at.or(m.delivered_at));
                let mut tree = crate::comms::task_tree(&tasks, messages).ok_or(ManagerError::NotFound(*id))?;
                for task in &tasks {
                    crate::comms::add_subagents_to_tree(&mut tree, task.id, task.spec.agent, &self.cli_subagents(task.id)?);
                }
                tree.reviews = self.comms_reviews(&tasks)?;
                Ok(tree)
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
        if !out.is_empty() {
            crate::comms::own_by_tasks(&mut out, &self.inner.store.session_task_ids()?);
        }
        Ok(out)
    }

    /// A conta do `agent` é um plano por assinatura: o Codex grava o plano (`plan`) na sessão; Claude
    /// Code e Antigravity não gravam, e o plano se reconhece por ter limites de plano registrados. O Oh
    /// My Pi não informa o plano, mas o custo dele é sempre o preço de lista (ver [`crate::cost`]).
    pub(super) fn subscription(&self, agent: AgentKind, plan: Option<&str>) -> bool {
        plan.is_some()
            || (matches!(agent, AgentKind::ClaudeCode | AgentKind::Agy)
                && self.inner.usage_limits.lock().unwrap().keys().any(|(a, _)| *a == agent))
    }

    /// Uso das sessões locais no mesmo formato do das tarefas (`source: session`).
    pub async fn session_usage(&self, days: u32, tz_offset_minutes: i32) -> Result<Vec<UsageRow>> {
        let tz = tz_offset_minutes.clamp(-14 * 60, 14 * 60);
        crate::store::off_runtime(|| self.durable_usage(&crate::store::HistoryFilter {
            source: crate::store::HistorySource::Sessions, from: Some(usage_since(days, tz)), tz_offset: Some(tz), ..Default::default()
        }))
    }

    /// Uso e custo vêm do histórico; contagens de mensagens e ferramentas vêm do índice descartável.
    /// A lista é a das sessões do índice: o histórico guarda também as que saíram (conta removida,
    /// arquivo apagado), que continuam só na aba Uso.
    pub async fn session_stats(&self, only: Option<(AgentKind, &str)>) -> Result<Vec<crate::session_stats::SessionStats>> {
        use crate::session_stats::SessionStats;
        let (totals, activity) = crate::store::off_runtime(|| -> anyhow::Result<_> {
            Ok((self.inner.store.durable_session_totals(only)?, self.inner.store.session_stat_rows(only)?))
        })?;
        let entry = |agent, id| (SessionStats {
            agent, id, models: Vec::new(), tokens: Default::default(), cost_usd: None, cost_estimated: false,
            api_equivalent_usd: None, plan: None, messages: 0, tool_calls: 0, tool_errors: 0,
            first_at: None, last_at: None,
        }, Vec::new());
        let mut by_session = HashMap::new();
        for row in totals {
            let (stats, models) = by_session.entry((row.agent, row.id.clone())).or_insert_with(|| entry(row.agent, row.id));
            stats.tokens = stats.tokens + row.tokens;
            if let Some(usd) = row.spent { stats.cost_usd = Some(stats.cost_usd.unwrap_or_default() + usd); }
            stats.cost_estimated |= row.estimated;
            if let Some(usd) = row.equivalent { stats.api_equivalent_usd = Some(stats.api_equivalent_usd.unwrap_or_default() + usd); }
            stats.plan = stats.plan.take().or(row.plan);
            stats.first_at = match (stats.first_at, row.first_at) { (Some(a), Some(b)) => Some(a.min(b)), (a, b) => a.or(b) };
            stats.last_at = stats.last_at.max(row.last_at);
            if let Some(model) = row.model { models.push((model, row.tokens.input + row.tokens.output)); }
        }
        let mut indexed = std::collections::HashSet::new();
        for row in activity {
            indexed.insert((row.agent, row.id.clone()));
            let (stats, _) = by_session.entry((row.agent, row.id.clone())).or_insert_with(|| entry(row.agent, row.id));
            stats.messages += row.messages;
            stats.tool_calls += row.tool_calls;
            stats.tool_errors += row.tool_errors;
            // Estas datas descrevem a conversa, inclusive quando não houve medição de uso.
            stats.first_at = match (stats.first_at, row.first_at) { (Some(a), Some(b)) => Some(a.min(b)), (a, b) => a.or(b) };
            stats.last_at = stats.last_at.max(row.last_at);
        }
        let mut list: Vec<_> = by_session
            .into_iter()
            .filter(|(key, _)| indexed.contains(key))
            .map(|(_, (mut stats, mut models))| {
                models.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
                stats.models = models.into_iter().map(|(m, _)| m).collect();
                stats
            })
            .collect();
        list.sort_by_key(|s| std::cmp::Reverse(s.last_at));
        Ok(list)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::{SessionFile, Store};

    const AGENT: AgentKind = AgentKind::ClaudeCode;

    struct Scene {
        manager: Manager,
        cwd: String,
        _dir: tempfile::TempDir,
    }

    impl Scene {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let manager = Manager::with_binaries(Store::in_memory().unwrap(), HashMap::new()).unwrap();
            let cwd = manager.add_project(dir.path().to_str().unwrap(), None).unwrap().path;
            Self { manager, cwd, _dir: dir }
        }

        fn signal(&self, phase: SessionPhase, at: DateTime<Utc>) {
            let key = SessionRef { agent: AGENT, id: "s".into(), root: None };
            let entry = SessionLifecycle { cwd: self.cwd.clone(), started: None, at, phase, background: 2 };
            self.manager.inner.session_lifecycle.lock().unwrap().insert(key, entry);
        }

        fn wrote(&self, id: &str, parent: Option<&str>, at: DateTime<Utc>) {
            let file = SessionFile {
                path: format!("{}/{id}.jsonl", self.cwd), size: 1, mtime: at.timestamp(), offset: 1, state: Default::default(),
                skipped: false, parent: parent.map(Into::into), root: parent.map(Into::into),
            };
            self.manager.inner.store
                .save_session_chunk(AGENT, id, Some(&self.cwd), None, &file, false, &Default::default(), &[]).unwrap();
        }

        /// O estado da sessão na lista; `None` quando ela nem aparece.
        fn phase(&self, minutes: u32) -> Option<Option<SessionPhase>> {
            self.manager.active_sessions(minutes).unwrap().into_iter().find(|s| s.id == "s").map(|s| s.phase)
        }
    }

    /// Um instante em segundo cheio, como o horário dos arquivos no índice.
    fn ago(seconds: i64) -> DateTime<Utc> {
        DateTime::from_timestamp(Utc::now().timestamp() - seconds, 0).unwrap()
    }

    #[test]
    fn aguardando_vale_ate_a_folga_depois_do_sinal() {
        let scene = Scene::new();
        scene.signal(SessionPhase::Waiting, ago(60));
        assert_eq!(scene.phase(5), Some(Some(SessionPhase::Waiting)), "sem histórico, vale o sinal");
        let at = ago(60);
        scene.signal(SessionPhase::Waiting, at);
        scene.wrote("s", None, at - TimeDelta::seconds(30));
        assert_eq!(scene.phase(5), Some(Some(SessionPhase::Waiting)));
        scene.wrote("s", None, at + WAITING_SLACK);
        assert_eq!(scene.phase(5), Some(Some(SessionPhase::Waiting)), "no limite ainda vale");
        scene.wrote("s", None, at + WAITING_SLACK + TimeDelta::seconds(1));
        assert_eq!(scene.phase(5), Some(None), "depois do limite, sem estado");
    }

    #[test]
    fn filha_mexida_depois_do_sinal_tira_o_aguardando_e_o_stop_seguinte_devolve() {
        let scene = Scene::new();
        let at = ago(60);
        scene.signal(SessionPhase::Waiting, at);
        scene.wrote("s", None, at);
        scene.wrote("filha", Some("s"), at + TimeDelta::seconds(5));
        assert_eq!(scene.phase(5), Some(Some(SessionPhase::Waiting)));
        scene.wrote("filha", Some("s"), at + TimeDelta::seconds(20));
        assert_eq!(scene.phase(5), Some(None));
        scene.signal(SessionPhase::Waiting, at + TimeDelta::seconds(18));
        assert_eq!(scene.phase(5), Some(Some(SessionPhase::Waiting)));
    }

    #[test]
    fn fora_da_janela_o_aguardando_superado_sai_da_lista() {
        let scene = Scene::new();
        let at = ago(20 * 60);
        scene.signal(SessionPhase::Waiting, at);
        scene.wrote("s", None, at + TimeDelta::seconds(5));
        assert_eq!(scene.phase(5), Some(Some(SessionPhase::Waiting)));
        scene.wrote("filha", Some("s"), at + TimeDelta::seconds(120));
        assert_eq!(scene.phase(5), None);
        assert_eq!(scene.phase(60), Some(None), "na janela maior, aparece sem estado");
    }

    #[test]
    fn rodando_e_encerrada_nao_mudam_com_o_historico() {
        let scene = Scene::new();
        let at = ago(60);
        scene.wrote("s", None, at + TimeDelta::seconds(40));
        for phase in [SessionPhase::Running, SessionPhase::Ended] {
            scene.signal(phase, at);
            assert_eq!(scene.phase(5), Some(Some(phase)));
        }
    }
    /// Uma resposta do modelo na sessão `s`, com o horário da linha.
    fn answered(scene: &Scene, at: DateTime<Utc>) {
        let line = serde_json::json!({ "type": "assistant", "timestamp": at.to_rfc3339(),
            "message": { "id": "m", "model": "claude-x", "content": [], "usage": { "input_tokens": 1, "output_tokens": 1 } } });
        let parsed = crate::session_stats::parse_lines(AGENT, &format!("{line}\n"), &mut Default::default());
        let file = SessionFile {
            path: format!("{}/s.jsonl", scene.cwd), size: 1, mtime: at.timestamp(), offset: 1, state: Default::default(),
            skipped: false, parent: None, root: None,
        };
        scene.manager.inner.store
            .save_session_chunk(AGENT, "s", Some(&scene.cwd), None, &file, false, &parsed.buckets, &[]).unwrap();
    }

    const BACKGROUND: Option<Option<SessionPhase>> = Some(Some(SessionPhase::Background));

    #[test]
    fn em_segundo_plano_so_a_resposta_da_propria_sessao_invalida() {
        let scene = Scene::new();
        let at = ago(120);
        scene.signal(SessionPhase::Background, at);
        assert_eq!(scene.phase(5), BACKGROUND, "sem histórico, vale o sinal");
        answered(&scene, at);
        scene.wrote("filha", Some("s"), at + TimeDelta::seconds(60));
        assert_eq!(scene.phase(5), BACKGROUND, "a filha andar é normal");
        scene.wrote("s", None, at + TimeDelta::seconds(60));
        assert_eq!(scene.phase(5), BACKGROUND, "registro de controle muda o arquivo da mãe sem turno novo");
        answered(&scene, at + WAITING_SLACK);
        assert_eq!(scene.phase(5), BACKGROUND, "no limite da folga ainda vale");
        answered(&scene, at + WAITING_SLACK + TimeDelta::seconds(1));
        assert_eq!(scene.phase(5), Some(None));
        let listed = scene.manager.active_sessions(5).unwrap().into_iter().find(|s| s.id == "s").unwrap();
        assert_eq!(listed.background_subagents, None, "sem o estado, sem a contagem");
    }

    #[test]
    fn filha_que_grava_mantem_o_segundo_plano_alem_do_prazo() {
        let scene = Scene::new();
        let at = ago(LIFECYCLE_TTL.num_seconds() + 600);
        scene.signal(SessionPhase::Background, at);
        answered(&scene, at);
        scene.wrote("filha", Some("s"), ago(60));
        assert_eq!(scene.phase(5), BACKGROUND);
        assert_eq!(scene.manager.active_sessions(5).unwrap()[0].background_subagents, Some(2));
        scene.wrote("filha", Some("s"), ago(20 * 60));
        assert_eq!(scene.phase(5), BACKGROUND, "fora da janela, dentro do prazo");
        assert_eq!(scene.manager.active_sessions(5).unwrap()[0].background_subagents, Some(2));
        scene.wrote("filha", Some("s"), ago(LIFECYCLE_TTL.num_seconds() + 5));
        assert_eq!(scene.phase(5), None, "tudo quieto: expirou");
        assert_eq!(scene.phase(24 * 60), Some(None));

        scene.signal(SessionPhase::Waiting, at);
        scene.wrote("filha", Some("s"), ago(60));
        assert_eq!(scene.phase(5), Some(None), "o prazo só se estende em segundo plano");
    }
}
