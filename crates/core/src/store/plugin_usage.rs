//! As contagens de uso dos plugins e os limites que os serviços informaram ([`crate::plugin_usage`], ADR 0080).

use chrono::{DateTime, Utc};
use rusqlite::{Connection, params};

use super::Store;
use crate::plugin_usage::{PluginLimit, UsageCount, UsageKey, UsageKind, UsageOrigin, UsageOutcome};

pub(super) fn init(conn: &Connection) -> anyhow::Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS plugin_usage (
             hour       INTEGER NOT NULL,
             plugin     TEXT NOT NULL,
             version    TEXT NOT NULL,
             kind       TEXT NOT NULL,
             name       TEXT NOT NULL,
             origin     TEXT NOT NULL,
             outcome    TEXT NOT NULL,
             code       INTEGER NOT NULL,
             calls      INTEGER NOT NULL,
             total_us   INTEGER NOT NULL,
             max_us     INTEGER NOT NULL,
             solo       INTEGER NOT NULL,
             solo_us    INTEGER NOT NULL,
             http_calls INTEGER NOT NULL,
             http_us    INTEGER NOT NULL,
             last_ms    INTEGER NOT NULL,
             PRIMARY KEY (hour, plugin, version, kind, name, origin, outcome, code)
         ) WITHOUT ROWID;
         CREATE TABLE IF NOT EXISTS plugin_limits (
             plugin   TEXT NOT NULL,
             host     TEXT NOT NULL,
             resource TEXT NOT NULL,
             data     TEXT NOT NULL,
             PRIMARY KEY (plugin, host, resource)
         ) WITHOUT ROWID;",
    )?;
    Ok(())
}

impl Store {
    /// Soma as contagens às que já estão no banco, guarda os limites e apaga o que é de antes de `keep_from`.
    pub fn add_plugin_usage(&self, counts: &[(UsageKey, UsageCount)], limits: &[(String, PluginLimit)], keep_from: i64) -> anyhow::Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        {
            let mut add = tx.prepare_cached(
                "INSERT INTO plugin_usage (hour, plugin, version, kind, name, origin, outcome, code,
                                           calls, total_us, max_us, solo, solo_us, http_calls, http_us, last_ms)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)
                 ON CONFLICT DO UPDATE SET calls = calls + excluded.calls, total_us = total_us + excluded.total_us,
                     max_us = MAX(max_us, excluded.max_us), solo = solo + excluded.solo, solo_us = solo_us + excluded.solo_us,
                     http_calls = http_calls + excluded.http_calls, http_us = http_us + excluded.http_us,
                     last_ms = MAX(last_ms, excluded.last_ms)",
            )?;
            for (k, c) in counts {
                add.execute(params![
                    k.hour, k.plugin, k.version, k.kind.as_str(), k.name, k.origin.as_str(), k.outcome.as_str(), k.code,
                    c.calls as i64, c.total_us as i64, c.max_us as i64, c.solo as i64, c.solo_us as i64, c.http_calls as i64, c.http_us as i64, c.last_ms,
                ])?;
            }
            let mut limit = tx.prepare_cached(
                "INSERT INTO plugin_limits (plugin, host, resource, data) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT DO UPDATE SET data = excluded.data",
            )?;
            for (plugin, l) in limits {
                limit.execute(params![plugin, l.host, l.resource, serde_json::to_string(l)?])?;
            }
            tx.execute("DELETE FROM plugin_usage WHERE hour < ?1", [keep_from])?;
            tx.execute("DELETE FROM plugin_limits WHERE unixepoch(json_extract(data, '$.seen_at')) < ?1", [keep_from.saturating_mul(3600)])?;
        }
        Ok(tx.commit()?)
    }

    /// As contagens desde a hora `since`, com as horas somadas (`hour` vem 0). `plugin`: só as dele.
    pub fn plugin_usage(&self, plugin: Option<&str>, since: i64) -> anyhow::Result<Vec<(UsageKey, UsageCount)>> {
        let conn = self.read();
        let mut stmt = conn.prepare_cached(
            "SELECT plugin, version, kind, name, origin, outcome, code, SUM(calls), SUM(total_us), MAX(max_us), SUM(solo),
                    SUM(solo_us), SUM(http_calls), SUM(http_us), MAX(last_ms)
             FROM plugin_usage WHERE hour >= ?1 AND (?2 IS NULL OR plugin = ?2)
             GROUP BY plugin, version, kind, name, origin, outcome, code",
        )?;
        let rows = stmt.query_map(params![since, plugin], |r| {
            let text = |i: usize| r.get::<_, String>(i);
            let number = |i: usize| r.get::<_, i64>(i).map(|n| n.max(0) as u64);
            // Um nome que esta versão não conhece (o banco já foi de uma mais nova) fica de fora.
            let known = (UsageKind::parse(&text(2)?), UsageOrigin::parse(&text(4)?), UsageOutcome::parse(&text(5)?));
            let (Some(kind), Some(origin), Some(outcome)) = known else { return Ok(None) };
            let key = UsageKey { hour: 0, plugin: text(0)?, version: text(1)?, kind, name: text(3)?, origin, outcome, code: r.get(6)? };
            let count = UsageCount {
                calls: number(7)?, total_us: number(8)?, max_us: number(9)?, solo: number(10)?, solo_us: number(11)?,
                http_calls: number(12)?, http_us: number(13)?, last_ms: r.get(14)?,
            };
            Ok(Some((key, count)))
        })?;
        Ok(rows.filter_map(Result::transpose).collect::<Result<_, _>>()?)
    }

    pub fn plugin_limits(&self) -> anyhow::Result<Vec<(String, PluginLimit)>> {
        let conn = self.read();
        let mut stmt = conn.prepare("SELECT plugin, data FROM plugin_limits")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?.collect::<Result<Vec<_>, _>>()?;
        Ok(rows.into_iter().filter_map(|(plugin, data)| Some((plugin, serde_json::from_str(&data).ok()?))).collect())
    }

    /// Esquece tudo: a medição foi desligada.
    pub fn clear_plugin_usage(&self) -> anyhow::Result<()> {
        Ok(self.conn().execute_batch("DELETE FROM plugin_usage; DELETE FROM plugin_limits;")?)
    }
}

/// A primeira hora que continua guardada.
pub(crate) fn keep_from(now: DateTime<Utc>, days: u32) -> i64 {
    crate::plugin_usage::hour_of(now) - i64::from(days) * 24
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn soma_na_mesma_hora_apaga_o_antigo_e_sobrevive_a_reabrir() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("av.db");
        let key = |hour, plugin: &str| UsageKey {
            hour, plugin: plugin.into(), version: "1".into(), kind: UsageKind::Http, name: "a.com".into(),
            origin: UsageOrigin::Agent, outcome: UsageOutcome::Login, code: 401,
        };
        let count = |calls, max_us, last_ms| UsageCount { calls, total_us: 10, max_us, last_ms, ..Default::default() };
        let limit = |remaining| PluginLimit { host: "a.com".into(), resource: String::new(), limit: 10, remaining, reset_at: None, seen_at: Utc::now() };
        {
            let store = Store::open(&path).unwrap();
            store.add_plugin_usage(&[(key(5, "x"), count(1, 9, 1)), (key(100, "x"), count(2, 7, 2))], &[("x".into(), limit(4))], 0).unwrap();
            store.add_plugin_usage(&[(key(100, "x"), count(3, 5, 9)), (key(100, "y"), count(1, 1, 1))], &[("x".into(), limit(3))], 50).unwrap();
        }
        let store = Store::open(&path).unwrap();
        let rows = store.plugin_usage(Some("x"), 0).unwrap();
        assert_eq!(rows, [(key(0, "x"), UsageCount { calls: 5, total_us: 20, max_us: 7, last_ms: 9, ..Default::default() })]);
        assert_eq!((store.plugin_usage(None, 0).unwrap().len(), store.plugin_usage(None, 101).unwrap().len()), (2, 0));
        assert_eq!(store.plugin_limits().unwrap()[0].1.remaining, 3);
        store.add_plugin_usage(&[], &[], crate::plugin_usage::hour_of(Utc::now()) - 1).unwrap();
        assert_eq!(store.plugin_limits().unwrap().len(), 1, "visto agora");
        store.add_plugin_usage(&[(key(i64::MAX / 3600 - 1, "x"), count(1, 1, 1))], &[], crate::plugin_usage::hour_of(Utc::now()) + 2).unwrap();
        assert!(store.plugin_limits().unwrap().is_empty(), "o limite segue a retenção");
        store.clear_plugin_usage().unwrap();
        assert!(store.plugin_usage(None, 0).unwrap().is_empty() && store.plugin_limits().unwrap().is_empty());
    }
}
