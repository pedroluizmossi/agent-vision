//! O uso dos plugins no banco: quem mede é o daemon ([`crate::plugin_usage`]).

use chrono::Utc;

use super::{Manager, ManagerError, Result};
use crate::plugin_usage::{DEFAULT_KEEP_DAYS, KEEP_DAYS_KEY, MAX_KEEP_DAYS, PluginLimit, SUMMARY_HOURS, UsageCount, UsageKey, hour_of};
use crate::store::plugin_usage::keep_from;

impl Manager {
    /// Por quantos dias guardar; 0 é desligado.
    pub fn plugin_usage_days(&self) -> Result<u32> {
        Ok(self.load_setting::<Option<u32>>(KEEP_DAYS_KEY)?.unwrap_or(DEFAULT_KEEP_DAYS).min(MAX_KEEP_DAYS))
    }

    /// Desligar também apaga o que já foi contado.
    pub fn set_plugin_usage_days(&self, days: u32) -> Result<()> {
        if days > MAX_KEEP_DAYS {
            return Err(ManagerError::Invalid(format!("o uso dos plugins fica guardado por até {MAX_KEEP_DAYS} dias")));
        }
        self.save_setting(KEEP_DAYS_KEY, &days)?;
        match days {
            0 => self.inner.store.clear_plugin_usage()?,
            _ => self.inner.store.add_plugin_usage(&[], &[], keep_from(Utc::now(), days))?,
        }
        Ok(())
    }

    pub fn add_plugin_usage(&self, counts: &[(UsageKey, UsageCount)], limits: &[(String, PluginLimit)]) -> Result<()> {
        let days = self.plugin_usage_days()?;
        if days == 0 {
            return Ok(());
        }
        Ok(self.inner.store.add_plugin_usage(counts, limits, keep_from(Utc::now(), days))?)
    }

    /// As contagens das últimas [`SUMMARY_HOURS`] horas, de todos, e os limites conhecidos.
    #[allow(clippy::type_complexity)]
    pub fn recent_plugin_usage(&self) -> Result<(Vec<(UsageKey, UsageCount)>, Vec<(String, PluginLimit)>)> {
        let since = hour_of(Utc::now()) - SUMMARY_HOURS + 1;
        Ok((self.inner.store.plugin_usage(None, since)?, self.inner.store.plugin_limits()?))
    }

    /// Tudo o que está guardado de um plugin.
    pub fn plugin_usage_of(&self, plugin: &str) -> Result<Vec<(UsageKey, UsageCount)>> {
        Ok(self.inner.store.plugin_usage(Some(plugin), 0)?)
    }
}
