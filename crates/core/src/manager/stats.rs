//! Estatísticas, busca, saúde do daemon e estimativa.

use std::collections::HashMap;

use chrono::Utc;
use uuid::Uuid;

use crate::estimate::{self, EstimateBasis, TaskEstimate};
use crate::model::{AgentKind, Project, ProjectScope, SearchResult, Task, TaskCounts, TaskFilter, UsageRow};
use crate::store::StoreFilter;

use super::{Health, Manager, ManagerError, Result, usage_since};

impl Manager {
    /// Busca de texto em tarefas e conversas; com `project`, só as tarefas daquela pasta.
    pub fn search(&self, text: &str, limit: usize, project: Option<Uuid>) -> Result<Vec<SearchResult>> {
        self.search_scope(text, limit, project.map(ProjectScope::Project))
    }

    pub fn search_scope(&self, text: &str, limit: usize, project: Option<ProjectScope>) -> Result<Vec<SearchResult>> {
        let filter = self.store_filter(&TaskFilter {
            project,
            chat: None,
            ..Default::default()
        })?;
        Ok(self.inner.store.search_in(text, limit.clamp(1, 200), &filter)?)
    }

    /// Ferramentas mais chamadas por agent nos últimos `days` dias.
    /// Ferramentas mais chamadas por agent nos últimos `days` dias, nas tarefas e/ou nas sessões locais.
    /// Com as duas origens, soma por (agent, ferramenta); `tasks` passa a contar tarefas e sessões.
    pub fn tool_usage(&self, days: u32, tasks: bool, sessions: bool) -> Result<Vec<crate::model::ToolUsage>> {
        let since = Utc::now() - chrono::Duration::days(i64::from(days.clamp(1, 366)));
        let mut rows = Vec::new();
        if tasks {
            rows.extend(self.inner.store.tool_usage(since, 200)?);
        }
        if sessions {
            rows.extend(self.inner.store.session_tool_usage(since, 200)?);
        }
        let mut sum: HashMap<(AgentKind, String), crate::model::ToolUsage> = HashMap::new();
        for row in rows {
            let entry = sum.entry((row.agent, row.tool.clone())).or_insert(crate::model::ToolUsage { calls: 0, tasks: 0, ..row.clone() });
            entry.calls += row.calls;
            entry.tasks += row.tasks;
        }
        let mut out: Vec<_> = sum.into_values().collect();
        out.sort_by(|a, b| b.calls.cmp(&a.calls).then_with(|| a.tool.cmp(&b.tool)));
        out.truncate(200);
        Ok(out)
    }

    /// Tarefas, falhas e custo por preset nos últimos `days` dias (só tarefas enviadas com preset).
    pub fn preset_usage(&self, days: u32) -> Result<Vec<crate::model::PresetUsage>> {
        let since = Utc::now() - chrono::Duration::days(i64::from(days.clamp(1, 366)));
        Ok(self.inner.store.preset_usage(since)?)
    }

    /// Consumo (gasto mais equivalente em API) das últimas 24 h dentro da pasta do projeto.
    pub fn project_spent_last_day(&self, project: &Project) -> Result<f64> {
        Ok(self.inner.store.cost_since_in(Utc::now() - chrono::Duration::hours(24), &project.path)?)
    }

    /// Consumo (gasto mais equivalente em API) das tarefas criadas nas últimas 24 horas.
    pub fn spent_last_day(&self) -> Result<f64> {
        Ok(self.inner.store.cost_since(Utc::now() - chrono::Duration::hours(24))?)
    }

    /// Uso dos últimos `days` dias (contando hoje) no fuso do cliente.
    pub fn usage(&self, days: u32, tz_offset_minutes: i32) -> Result<Vec<UsageRow>> {
        let tz = tz_offset_minutes.clamp(-14 * 60, 14 * 60);
        self.durable_usage(&crate::store::HistoryFilter {
            source: crate::store::HistorySource::Tasks, from: Some(usage_since(days, tz)), tz_offset: Some(tz), ..Default::default()
        })
    }

    /// Saúde do projeto nos últimos `days` dias (contando hoje) e nos `days` anteriores, no fuso do cliente.
    /// Uma pasta é do projeto mais específico que a contém.
    pub fn project_health(&self, id: Uuid, days: u32, tz_offset_minutes: i32, cost: crate::health::HealthCost) -> Result<crate::health::ProjectHealth> {
        let projects = self.projects()?;
        if !projects.iter().any(|p| p.id == id) {
            return Err(ManagerError::ProjectNotFound(id));
        }
        let own = |cwd: &str| super::projects::project_of(&projects, cwd).is_some_and(|p| p.id == id);
        let days = days.clamp(1, 183);
        let tz = tz_offset_minutes.clamp(-14 * 60, 14 * 60);
        let mut rows = self.usage(days * 2, tz)?;
        rows.retain(|row| own(&row.cwd));
        let mut tasks = self.inner.store.tasks_created_since(usage_since(days * 2, tz))?;
        tasks.retain(|task| own(task.origin()));
        let today = (Utc::now() + chrono::Duration::minutes(tz.into())).date_naive();
        let mut health = crate::health::summarize(&rows, tasks, days, today, tz, cost);
        // O mesmo período dos números acima: do primeiro dia, na hora local, até agora.
        let first = today - chrono::Days::new(u64::from(days) - 1);
        let from = first.and_time(chrono::NaiveTime::MIN).and_utc() - chrono::Duration::minutes(tz.into());
        let outcomes = self.inner.store.read_work(|conn| super::work::outcomes::rows(conn, id))?;
        health.deliveries = super::work::outcomes::summarize(&outcomes, from, Utc::now() + chrono::Duration::days(1));
        Ok(health)
    }

    pub fn durable_usage(&self, filter: &crate::store::HistoryFilter) -> Result<Vec<UsageRow>> {
        Ok(self.inner.store.durable_usage(filter)?)
    }

    pub fn usage_history(&self, filter: &crate::store::HistoryFilter) -> Result<crate::store::UsageHistory> {
        Ok(self.inner.store.usage_history(filter)?)
    }

    pub fn usage_export(&self, filter: &crate::store::HistoryFilter, sep: char) -> Result<String> {
        Ok(self.inner.store.usage_export(filter, sep)?)
    }

    pub fn purge_usage(&self, purge: &crate::store::UsagePurge) -> Result<crate::store::UsagePurged> {
        Ok(self.inner.store.purge_usage(purge)?)
    }

    /// Recalcula o histórico durável de uso retroativamente com o status atual de assinatura e os
    /// preços disponíveis (`model_prices`, Oh My Pi em cache, tabelas embutidas e benchmarks do
    /// Artificial Analysis).
    pub fn recalculate_usage(&self) -> Result<crate::store::UsageRecalculated> {
        let mut pricing = self.inner.store.history_session_pricing()?;
        pricing.catalog = self.cached_models(AgentKind::Omp);
        pricing.claude_subscription = self.subscription(AgentKind::ClaudeCode, None);
        Ok(self.inner.store.recalculate_usage(&pricing)?)
    }

    /// Gasto do diário (resumos, panoramas e falas) dos últimos `days` dias no fuso do cliente.
    pub fn journal_usage(&self, days: u32, tz_offset_minutes: i32) -> Result<Vec<UsageRow>> {
        let tz = tz_offset_minutes.clamp(-14 * 60, 14 * 60);
        Ok(self.inner.store.journal_usage(usage_since(days, tz), tz)?)
    }

    /// Atividade por dia da semana e hora local nos últimos `days` dias, das tarefas e/ou das sessões.
    pub fn hour_activity(&self, days: u32, tz_offset_minutes: i32, tasks: bool, sessions: bool) -> Result<Vec<crate::model::HourActivity>> {
        let tz = tz_offset_minutes.clamp(-14 * 60, 14 * 60);
        let since = usage_since(days, tz);
        let mut sum: std::collections::BTreeMap<(u8, u8), u64> = Default::default();
        let mut rows = Vec::new();
        if tasks {
            rows.extend(self.inner.store.task_hours(since, tz)?);
        }
        if sessions {
            rows.extend(self.inner.store.session_hours(since, tz)?);
        }
        for row in rows {
            *sum.entry((row.weekday, row.hour)).or_default() += row.count;
        }
        Ok(sum.into_iter().map(|((weekday, hour), count)| crate::model::HourActivity { weekday, hour, count }).collect())
    }

    /// As `limit` tarefas mais caras dos últimos `days` dias (no fuso do cliente).
    pub fn costliest_tasks(&self, days: u32, tz_offset_minutes: i32, limit: usize) -> Result<Vec<Task>> {
        let tz = tz_offset_minutes.clamp(-14 * 60, 14 * 60);
        Ok(self.inner.store.costliest_tasks(usage_since(days, tz), limit.clamp(1, 50))?)
    }

    /// Contagem por status; `status` e `review` do filtro não se aplicam.
    pub fn task_counts(&self, filter: &TaskFilter) -> Result<TaskCounts> {
        let filter = self.store_filter(filter)?;
        Ok(self.inner.store.task_counts(&filter)?)
    }

    /// Etiquetas em uso e quantas tarefas têm cada uma.
    pub fn labels(&self) -> Result<Vec<crate::model::LabelCount>> {
        Ok(self.inner.store.labels()?)
    }

    /// Anota mensagens do barramento perdidas por um ouvinte lento (aparece em `health`).
    pub fn note_bus_lag(&self, missed: u64) {
        self.inner.bus_lagged.fetch_add(missed, std::sync::atomic::Ordering::Relaxed);
    }

    /// Números para saber se o daemon está saudável: tarefas ativas, ouvintes e banco.
    pub fn health(&self) -> Health {
        let counts = self.inner.store.task_counts(&StoreFilter::default()).unwrap_or_default();
        Health {
            running: counts.running,
            queued: counts.queued,
            processes: self.inner.running.lock().unwrap().len(),
            subscribers: self.inner.bus.receiver_count(),
            bus_lagged: self.inner.bus_lagged.load(std::sync::atomic::Ordering::Relaxed),
            db_bytes: self.inner.store.size_bytes().ok(),
            formats: self.formats(),
        }
    }

    /// Soma uma contagem de linhas lidas de `agent` (o indexador e o `Runner` chamam).
    pub fn note_formats(&self, agent: AgentKind, source: crate::formats::FormatSource, tally: crate::formats::Tally) {
        self.inner.formats.record(agent, source, tally);
    }

    /// Linhas de log lidas por agent e origem e as que nenhum parser reconheceu (formato novo da CLI).
    pub fn formats(&self) -> Vec<crate::formats::FormatStats> {
        self.inner.formats.report()
    }
}

// --------------------------------------------------------------- estimativa

/// O que se quer estimar (`GET /api/stats/estimate`). Campos vazios não filtram.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct EstimateQuery {
    pub agent: Option<AgentKind>,
    pub model: Option<String>,
    pub preset_id: Option<Uuid>,
    pub project: Option<Uuid>,
}

impl Manager {
    /// Custo e duração típicos das tarefas parecidas terminadas nos últimos
    /// [`estimate::WINDOW_DAYS`] dias. Tenta o preset, depois agent + modelo e por fim só o
    /// agent, ficando com o primeiro critério que tiver [`estimate::MIN_SAMPLES`] tarefas.
    /// Sem preset, o agent é obrigatório; com preset, o agent e o modelo dele completam o que faltar.
    pub fn estimate(&self, query: &EstimateQuery) -> Result<TaskEstimate> {
        let preset = match query.preset_id {
            Some(id) => Some(self.presets()?.into_iter().find(|p| p.id == id).ok_or(ManagerError::PresetNotFound(id))?),
            None => None,
        };
        let agent = query
            .agent
            .or(preset.as_ref().map(|p| p.agent))
            .ok_or_else(|| ManagerError::Invalid("informe o agent ou o preset".into()))?;
        let model = query
            .model
            .clone()
            .or_else(|| preset.as_ref().and_then(|p| p.model.clone()))
            .map(|m| m.trim().to_owned())
            .filter(|m| !m.is_empty());

        let base = self.store_filter(&TaskFilter {
            project: query.project.map(ProjectScope::Project),
            ..TaskFilter::default()
        })?;
        let mut levels = Vec::new();
        if preset.is_some() {
            levels.push(EstimateBasis::Preset);
        }
        if model.is_some() {
            levels.push(EstimateBasis::Model);
        }
        levels.push(EstimateBasis::Agent);

        let since = Utc::now() - chrono::Duration::days(estimate::WINDOW_DAYS);
        let found = estimate::relax(&levels, |basis| {
            let (filter, model, preset) = match basis {
                EstimateBasis::Preset => (base.clone(), None, query.preset_id),
                EstimateBasis::Model => (StoreFilter { agent: Some(agent), ..base.clone() }, model.as_deref(), None),
                EstimateBasis::Agent => (StoreFilter { agent: Some(agent), ..base.clone() }, None, None),
            };
            self.inner.store.estimate_samples(since, &filter, model, preset, estimate::MAX_SAMPLES)
        })?;
        Ok(found.expect("o critério do agent sempre entra"))
    }
}
