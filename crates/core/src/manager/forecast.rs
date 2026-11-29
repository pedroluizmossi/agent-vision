//! Projeção do uso (`crate::forecast`): busca as linhas diárias do histórico e chama a conta pura.

use chrono::Utc;

use crate::forecast::{self, ForecastQuery, UsageForecast};
use crate::store::HistoryFilter;

use super::{Manager, Result};

impl Manager {
    pub fn usage_forecast(&self, query: &ForecastQuery) -> Result<UsageForecast> {
        let tz = query.tz_offset.clamp(-14 * 60, 14 * 60);
        let offset = chrono::Duration::minutes(tz.into());
        let today = (Utc::now() + offset).date_naive();
        let from = forecast::first_needed_day(query, today).and_hms_opt(0, 0, 0).expect("meia-noite").and_utc() - offset;
        let rows = self.durable_usage(&HistoryFilter {
            source: query.source, from: Some(from), project: query.project, agent: query.agent,
            model: query.model.clone(), preset: query.preset, tz_offset: Some(tz), ..Default::default()
        })?;
        Ok(forecast::build(&rows, query, today))
    }
}
