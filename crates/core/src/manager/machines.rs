//! As outras máquinas, para o daemon (`crate::machines`, ADR 0129): identidade, convites, máquinas e o central desta. Só hashes e
//! referências; a rede e os segredos são do daemon.

use std::path::Path;

use chrono::{DateTime, Utc};
use uuid::Uuid;

use super::{Manager, Result};
use crate::TaskCounts;
use crate::machines::{self, Central, Certificate, Continuity, Enrolled, Host, Identity, Machine};
use crate::store::StoreFilter;

impl Manager {
    /// A identidade deste daemon, criada no primeiro uso. `db` é o caminho do banco aberto.
    pub fn machine_identity(&self, db: &Path, host: &Host) -> Result<Identity> {
        Ok(machines::ensure(&self.inner.store, db, host)?)
    }

    /// Na subida, uma vez: `None` se este daemon nunca usou máquinas.
    pub fn check_machine_identity(&self, db: &Path, host: &Host) -> Result<Option<(Identity, Continuity)>> {
        Ok(machines::check(&self.inner.store, db, host)?)
    }

    /// Na parada limpa, depois da última gravação.
    pub fn seal_machine_identity(&self, db: &Path) -> Result<()> {
        Ok(machines::seal(&self.inner.store, db)?)
    }

    pub fn add_machine_invite(&self, code_hash: &str, expires_at: DateTime<Utc>) -> Result<()> {
        Ok(self.inner.store.add_machine_invite(code_hash, Utc::now(), expires_at)?)
    }

    pub fn clear_machine_invites(&self) -> Result<()> {
        Ok(self.inner.store.clear_machine_invites()?)
    }

    pub fn enroll_machine(&self, code_hash: &str, token_hash: &str, machine: &Machine) -> Result<Enrolled> {
        Ok(self.inner.store.enroll_machine(code_hash, token_hash, machine, Utc::now())?)
    }

    pub fn machines(&self) -> Result<Vec<Machine>> {
        Ok(self.inner.store.machines()?)
    }

    pub fn machine(&self, id: Uuid) -> Result<Option<Machine>> {
        Ok(self.inner.store.machine(id)?)
    }

    pub fn machine_by_token(&self, token_hash: &str) -> Result<Option<Machine>> {
        Ok(self.inner.store.machine_by_token(token_hash)?)
    }

    /// `false` se o token já não vale.
    pub fn update_machine(&self, token_hash: &str, change: impl FnOnce(&mut Machine)) -> Result<bool> {
        Ok(self.inner.store.update_machine(token_hash, change)?)
    }

    /// As tarefas de lá que mudaram com a saída dela; `None` se ela não existia.
    pub fn remove_machine(&self, id: Uuid) -> Result<Option<Vec<Uuid>>> {
        let changed = self.inner.store.remove_machine(id)?;
        if changed.is_some() {
            // Também o passo cujo código ainda nem saiu, que não tem tarefa na lista.
            self.sweep_remote_steps();
        }
        Ok(changed)
    }

    pub fn forget_machines(&self) -> Result<()> {
        self.inner.store.forget_machines()?;
        self.sweep_remote_steps();
        Ok(())
    }

    pub fn machines_certificate(&self) -> Result<Option<Certificate>> {
        Ok(self.inner.store.machines_certificate()?)
    }

    pub fn set_machines_certificate(&self, certificate: &Certificate) -> Result<()> {
        Ok(self.inner.store.set_machines_certificate(Some(certificate))?)
    }

    pub fn machine_central(&self) -> Result<Option<Central>> {
        Ok(self.inner.store.machine_central()?)
    }

    pub fn set_machine_central(&self, central: Option<&Central>) -> Result<()> {
        self.inner.store.set_machine_central(central)?;
        // Sair, ou entrar em outro, tirou as liberações.
        self.grants_changed();
        Ok(())
    }

    /// Quantas tarefas há em cada estado, no banco inteiro.
    pub fn all_task_counts(&self) -> Result<TaskCounts> {
        Ok(self.inner.store.task_counts(&StoreFilter::default())?)
    }
}
