//! As outras máquinas (`crate::machines`, ADR 0121): `machines` e `machine_invites` no central e, em `settings`, a identidade deste
//! daemon, o certificado e o central a que ele liga. **Do código e do token, só o SHA-256**; o valor nunca passa por aqui.
//!
//! Gastar o convite e gravar a máquina são uma transação: dois pedidos com o mesmo código não entram os dois.

use chrono::{DateTime, SecondsFormat, Utc};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::{Serialize, de::DeserializeOwned};
use uuid::Uuid;

use super::{Store, json_row, json_rows};
use crate::machines::{Central, Certificate, Enrolled, Machine, Record};

/// Quantas máquinas um central aceita.
pub const MAX_MACHINES: usize = 50;
/// Quantos convites ficam abertos; o mais velho sai.
const MAX_INVITES: usize = 20;

const IDENTITY: &str = "machine_identity";
const CERTIFICATE: &str = "machines_certificate";
pub(super) const CENTRAL: &str = "machine_central";

pub(super) fn init(conn: &Connection) -> anyhow::Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS machines (
             id         TEXT PRIMARY KEY,
             token_hash TEXT NOT NULL UNIQUE,
             data       TEXT NOT NULL
         );
         CREATE TABLE IF NOT EXISTS machine_invites (
             hash       TEXT PRIMARY KEY,
             expires_at TEXT NOT NULL
         );",
    )?;
    Ok(())
}

/// Com a mesma largura sempre, para o SQL comparar como texto.
pub(super) fn stamp(at: DateTime<Utc>) -> String {
    at.to_rfc3339_opts(SecondsFormat::Millis, true)
}

impl Store {
    fn machine_setting<T: DeserializeOwned>(&self, key: &str) -> anyhow::Result<Option<T>> {
        Ok(self.setting(key)?.map(|data| serde_json::from_str(&data)).transpose()?)
    }

    fn set_machine_setting(&self, key: &str, value: Option<&impl Serialize>) -> anyhow::Result<()> {
        match value {
            Some(value) => self.set_setting(key, &serde_json::to_string(value)?),
            None => {
                self.conn().execute("DELETE FROM settings WHERE key = ?1", [key])?;
                Ok(())
            }
        }
    }

    pub(crate) fn machine_identity(&self) -> anyhow::Result<Option<Record>> {
        self.machine_setting(IDENTITY)
    }

    pub(crate) fn set_machine_identity(&self, record: &Record) -> anyhow::Result<()> {
        self.set_machine_setting(IDENTITY, Some(record))
    }

    pub(crate) fn machines_certificate(&self) -> anyhow::Result<Option<Certificate>> {
        self.machine_setting(CERTIFICATE)
    }

    pub(crate) fn set_machines_certificate(&self, certificate: Option<&Certificate>) -> anyhow::Result<()> {
        self.set_machine_setting(CERTIFICATE, certificate)
    }

    pub(crate) fn machine_central(&self) -> anyhow::Result<Option<Central>> {
        self.machine_setting(CENTRAL)
    }

    pub(crate) fn set_machine_central(&self, central: Option<&Central>) -> anyhow::Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        match central {
            Some(central) => {
                tx.execute(
                    "INSERT INTO settings (key, data) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET data = excluded.data",
                    [CENTRAL, &serde_json::to_string(central)?],
                )?;
            }
            None => {
                tx.execute("DELETE FROM settings WHERE key = ?1", [CENTRAL])?;
            }
        }
        // O que foi liberado era para o central de antes (ADR 0122).
        super::remote_inbox::drop_grants(&tx, central.map(|central| central.id))?;
        Ok(tx.commit()?)
    }

    /// Guarda um convite e apaga os vencidos.
    pub(crate) fn add_machine_invite(&self, hash: &str, now: DateTime<Utc>, expires_at: DateTime<Utc>) -> anyhow::Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        tx.execute("DELETE FROM machine_invites WHERE expires_at <= ?1", [stamp(now)])?;
        tx.execute("INSERT INTO machine_invites (hash, expires_at) VALUES (?1, ?2)", [hash, &stamp(expires_at)])?;
        tx.execute(
            "DELETE FROM machine_invites WHERE hash NOT IN (SELECT hash FROM machine_invites ORDER BY expires_at DESC, rowid DESC LIMIT ?1)",
            [MAX_INVITES as i64],
        )?;
        Ok(tx.commit()?)
    }

    pub(crate) fn clear_machine_invites(&self) -> anyhow::Result<()> {
        self.conn().execute("DELETE FROM machine_invites", [])?;
        Ok(())
    }

    /// Gasta o convite e grava a máquina com o token novo. A que já existia com este id troca de token.
    pub(crate) fn enroll_machine(&self, code_hash: &str, token_hash: &str, machine: &Machine, now: DateTime<Utc>) -> anyhow::Result<Enrolled> {
        let mut conn = self.conn();
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if tx.execute("DELETE FROM machine_invites WHERE hash = ?1 AND expires_at > ?2", [code_hash, &stamp(now)])? == 0 {
            return Ok(Enrolled::BadCode);
        }
        let id = machine.id.to_string();
        let others: i64 = tx.query_row("SELECT COUNT(*) FROM machines WHERE id <> ?1", [&id], |r| r.get(0))?;
        if others as usize >= MAX_MACHINES {
            return Ok(Enrolled::Full);
        }
        tx.execute(
            "INSERT INTO machines (id, token_hash, data) VALUES (?1, ?2, ?3)
             ON CONFLICT(id) DO UPDATE SET token_hash = excluded.token_hash, data = excluded.data",
            params![id, token_hash, serde_json::to_string(machine)?],
        )?;
        tx.commit()?;
        Ok(Enrolled::Done)
    }

    /// Na ordem em que entraram.
    pub(crate) fn machines(&self) -> anyhow::Result<Vec<Machine>> {
        json_rows(&self.read(), "SELECT data FROM machines ORDER BY rowid", [])
    }

    pub(crate) fn machine(&self, id: Uuid) -> anyhow::Result<Option<Machine>> {
        json_row(&self.read(), "SELECT data FROM machines WHERE id = ?1", [id.to_string()])
    }

    pub(crate) fn machine_by_token(&self, token_hash: &str) -> anyhow::Result<Option<Machine>> {
        json_row(&self.read(), "SELECT data FROM machines WHERE token_hash = ?1", [token_hash])
    }

    /// Muda o que a máquina diz de si, se o token dela ainda é este. `false`: foi revogado ou trocado.
    pub(crate) fn update_machine(&self, token_hash: &str, change: impl FnOnce(&mut Machine)) -> anyhow::Result<bool> {
        let mut conn = self.conn();
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let Some(mut machine) = json_row::<Machine>(&tx, "SELECT data FROM machines WHERE token_hash = ?1", [token_hash])? else {
            return Ok(false);
        };
        change(&mut machine);
        tx.execute("UPDATE machines SET data = ?2 WHERE token_hash = ?1", [token_hash, &serde_json::to_string(&machine)?])?;
        tx.commit()?;
        Ok(true)
    }

    /// Apaga a máquina e, na mesma transação, encerra a fila de tarefas dela (`remote_tasks`). Devolve as tarefas que mudaram; `None` se ela não
    /// existia.
    pub(crate) fn remove_machine(&self, id: Uuid) -> anyhow::Result<Option<Vec<Uuid>>> {
        let mut conn = self.conn();
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if tx.query_row("DELETE FROM machines WHERE id = ?1 RETURNING 1", [id.to_string()], |_| Ok(())).optional()?.is_none() {
            return Ok(None);
        }
        let changed = super::remote_tasks::detach(&tx, id)?;
        tx.commit()?;
        Ok(Some(changed))
    }

    /// Esta pasta virou outro daemon: nada do que o de antes autorizou vale aqui.
    pub(crate) fn forget_machines(&self) -> anyhow::Result<()> {
        for machine in self.machines()? {
            self.remove_machine(machine.id)?;
        }
        self.clear_machine_invites()?;
        // As tarefas que o central pediu são da original: nesta pasta elas passam a ser locais.
        self.conn().execute_batch("DELETE FROM machine_grants; DELETE FROM remote_inbox; DELETE FROM remote_inbox_actions;")?;
        self.set_machines_certificate(None)
    }
}

#[cfg(test)]
mod tests {
    use chrono::Duration;

    use super::*;

    fn machine() -> Machine {
        Machine {
            id: Uuid::new_v4(),
            entry: Uuid::new_v4(),
            generation: Uuid::new_v4(),
            name: "servidor".into(),
            os: "linux".into(),
            version: "1".into(),
            created_at: Utc::now(),
            last_seen_at: None,
        }
    }

    #[test]
    fn o_convite_vale_uma_vez_e_ate_a_hora_dele() {
        let store = Store::in_memory().unwrap();
        let now = Utc::now();
        let first = machine();
        store.add_machine_invite("c1", now, now + Duration::minutes(10)).unwrap();
        store.add_machine_invite("c2", now, now + Duration::minutes(10)).unwrap();
        assert_eq!(store.enroll_machine("outro", "t0", &first, now).unwrap(), Enrolled::BadCode);
        assert_eq!(store.enroll_machine("c1", "t1", &first, now).unwrap(), Enrolled::Done);
        assert_eq!(store.enroll_machine("c1", "t2", &machine(), now).unwrap(), Enrolled::BadCode, "usado");
        assert_eq!(store.enroll_machine("c2", "t2", &machine(), now + Duration::minutes(10)).unwrap(), Enrolled::BadCode, "vencido");

        // A mesma máquina de novo: troca o token e não duplica.
        assert_eq!(store.enroll_machine("c2", "t3", &first, now).unwrap(), Enrolled::Done);
        assert!(store.machine_by_token("t1").unwrap().is_none());
        assert_eq!(store.machines().unwrap(), std::slice::from_ref(&first));
        assert!(!store.update_machine("t1", |m| m.name = "x".into()).unwrap());
        assert!(store.update_machine("t3", |m| m.name = "novo".into()).unwrap());
        assert_eq!(store.machine(first.id).unwrap().unwrap().name, "novo");
        assert!(store.remove_machine(first.id).unwrap().is_some() && store.remove_machine(first.id).unwrap().is_none());
    }

    #[test]
    fn central_cheio_nao_gasta_o_convite() {
        let store = Store::in_memory().unwrap();
        let now = Utc::now();
        for n in 0..MAX_MACHINES {
            store.add_machine_invite(&format!("c{n}"), now, now + Duration::minutes(10)).unwrap();
            assert_eq!(store.enroll_machine(&format!("c{n}"), &format!("t{n}"), &machine(), now).unwrap(), Enrolled::Done);
        }
        store.add_machine_invite("c", now, now + Duration::minutes(10)).unwrap();
        assert_eq!(store.enroll_machine("c", "t", &machine(), now).unwrap(), Enrolled::Full);
        let known = store.machines().unwrap()[0].clone();
        assert_eq!(store.enroll_machine("c", "t", &known, now).unwrap(), Enrolled::Done);
    }
}
