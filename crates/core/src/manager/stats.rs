//! Estatísticas, busca, saúde do daemon e estimativa.

use std::collections::HashMap;

use chrono::Utc;
use uuid::Uuid;

use crate::estimate::{self, EstimateBasis, TaskEstimate};
use crate::model::{AgentKind, OriginFilter, ProjectScope, SearchResult, Task, TaskCounts, TaskFilter, UsageRow};
use crate::store::{StoreFilter, WorkflowRunFilter};

use super::{Health, Manager, ManagerError, Result, usage_since};

impl Manager {
    /// Busca de texto em tarefas e conversas; com `project`, só as tarefas daquela pasta.
    pub fn search(&self, text: &str, limit: usize, project: Option<Uuid>) -> Result<Vec<SearchResult>> {
        self.search_scope(text, limit, project.map(ProjectScope::Project), &OriginFilter::default())
    }

    /// `origin` recorta os achados por quem pediu ([`crate::model::SearchHit::origin`]).
    pub fn search_scope(&self, text: &str, limit: usize, project: Option<ProjectScope>, origin: &OriginFilter) -> Result<Vec<SearchResult>> {
        let filter = self.store_filter(&TaskFilter {
            project,
            chat: None,
            ..Default::default()
        })?;
        Ok(self.inner.store.search_in(text, limit.clamp(1, 200), &filter, origin)?)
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

    /// Uso dos últimos `days` dias (contando hoje) no fuso do cliente.
    pub fn usage(&self, days: u32, tz_offset_minutes: i32) -> Result<Vec<UsageRow>> {
        let tz = tz_offset_minutes.clamp(-14 * 60, 14 * 60);
        self.durable_usage(&crate::store::HistoryFilter {
            source: crate::store::HistorySource::Tasks, from: Some(usage_since(days, tz)), tz_offset: Some(tz), ..Default::default()
        })
    }

    /// Entregas planejadas no período local, agrupadas por agent e modelo.
    pub fn project_deliveries(&self, id: Uuid, days: u32, tz_offset_minutes: i32) -> Result<Vec<crate::model::DeliveryGroup>> {
        self.project(id)?;
        let from = usage_since(days.clamp(1, 183), tz_offset_minutes.clamp(-840, 840));
        let outcomes = self.inner.store.read_work(|conn| super::work::outcomes::rows(conn, id))?;
        Ok(super::work::outcomes::summarize(&outcomes, from, Utc::now() + chrono::Duration::days(1)))
    }

    pub fn durable_usage(&self, filter: &crate::store::HistoryFilter) -> Result<Vec<UsageRow>> {
        Ok(self.inner.store.durable_usage(filter)?)
    }

    pub fn usage_history(&self, filter: &crate::store::HistoryFilter) -> Result<crate::store::UsageHistory> {
        Ok(self.inner.store.usage_history(filter)?)
    }

    /// O contexto por turno: as tarefas que mais crescem no período e, com `task`, a série dela ([`crate::turn_context`]).
    /// `scope` é o recorte da barra de projetos, com os espaços; `parts`, de quais turnos da série vem a composição.
    pub fn context_history(
        &self, filter: &crate::store::HistoryFilter, scope: Option<ProjectScope>, task: Option<Uuid>,
        parts: crate::turn_context::ContextParts,
    ) -> Result<crate::turn_context::ContextHistory> {
        let mut filter = filter.clone();
        let includes = match scope {
            Some(ProjectScope::Project(id)) => {
                filter.project = Some(id);
                None
            }
            Some(scope) => Some((matches!(scope, ProjectScope::Outside), self.scope_matcher(scope)?)),
            None => None,
        };
        // Turno sem projeto só está no recorte de fora de todos.
        let inside = |project: &crate::store::UsageProject| {
            includes.as_ref().is_none_or(|(outside, within)| project.path.as_deref().map_or(*outside, within))
        };
        Ok(self.inner.store.context_history(&filter, task, parts, inside)?)
    }

    /// Refaz pelo log o contexto dos turnos de antes do histórico dele, uma vez por banco. Devolve quantos gravou.
    pub fn backfill_turn_context(&self) -> Result<usize> {
        Ok(self.inner.store.backfill_turn_context()?)
    }

    /// Dá origem ao uso de antes dela, pelo log das tarefas e pelos arquivos das sessões, uma vez por banco. Lê arquivos: fora do runtime.
    pub fn backfill_usage_origin(&self) -> Result<usize> {
        Ok(self.inner.store.backfill_usage_origin()?)
    }

    pub fn usage_export(&self, filter: &crate::store::HistoryFilter, sep: char) -> Result<String> {
        Ok(self.inner.store.usage_export(filter, sep)?)
    }

    pub fn purge_usage(&self, purge: &crate::store::UsagePurge) -> Result<crate::store::UsagePurged> {
        Ok(self.inner.store.purge_usage(purge)?)
    }

    /// Recalcula o histórico durável de uso retroativamente com o status atual de assinatura e os
    /// preços disponíveis (`model_prices`, Oh My Pi em cache, tabelas embutidas e benchmarks do
    /// provedor de modelos).
    pub fn recalculate_usage(&self) -> Result<crate::store::UsageRecalculated> {
        let mut pricing = self.inner.store.history_session_pricing()?;
        pricing.catalog = self.cached_models(AgentKind::Omp, None);
        pricing.claude_subscription = self.subscription(AgentKind::ClaudeCode, None);
        pricing.agy_subscription = self.subscription(AgentKind::Agy, None);
        Ok(self.inner.store.recalculate_usage(&pricing)?)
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

    /// Quanto ainda vai acontecer sem ninguém pedir: agendamentos e bots com gatilho ligado, workflows no meio, conversas esperando algo e
    /// voltas depois do limite do plano. Sem nada disso nem tarefa, serviço ou terminal, o app encerra o daemon dele ao fechar (ADR 0112).
    pub fn automations(&self) -> Result<usize> {
        let store = &self.inner.store;
        let schedules = store.schedules()?.iter().filter(|s| s.enabled && s.next_run.is_some()).count();
        let bots = self.bots()?.iter().filter(|b| !b.paused && b.triggers.iter().any(|t| t.enabled)).count();
        let workflows = store.workflow_runs(&WorkflowRunFilter { open: true, ..Default::default() })?.len();
        Ok(schedules + bots + workflows + store.watch_waiters(false, None)?.len() + store.tasks_with_limit_resume()?.len())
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
