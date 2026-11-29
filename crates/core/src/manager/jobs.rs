//! Jobs no `Manager` (decisão 0017): iniciar, listar, cancelar e publicar no barramento. As regras
//! ficam no `//!` de [`crate::jobs`].

use std::future::Future;

use serde_json::Value;
use uuid::Uuid;

use super::{Manager, ManagerError, Result};
use crate::jobs::{CancelError, Job, JobHandle, JobSpec, Started, Update};
use crate::model::BusMessage;

impl Manager {
    /// Inicia `work` em segundo plano como um job, ou devolve o job do mesmo `kind` e `target` que já
    /// está rodando (sem iniciar `work`). Precisa ser chamado dentro do runtime do tokio.
    ///
    /// O `Ok` de `work` vai para `result`; o `Err`, para `error` (ou vira `cancelled`, se o usuário pediu).
    pub fn start_job<F, Fut>(&self, spec: JobSpec, work: F) -> Job
    where
        F: FnOnce(JobHandle) -> Fut + Send + 'static,
        Fut: Future<Output = Result<Option<Value>>> + Send + 'static,
    {
        let (job, cancel) = match self.inner.jobs.start(spec) {
            Started::Existing(job) => return job,
            Started::New(job, cancel) => (job, cancel),
        };
        self.publish(BusMessage::JobChanged(job.clone()));
        let handle = JobHandle { id: job.id, cancel, manager: self.clone() };
        let manager = self.clone();
        let id = job.id;
        tokio::spawn(async move {
            // Uma task à parte: se o trabalho entrar em pânico, o job fecha como falha em vez de ficar
            // rodando para sempre na lista.
            let outcome = match tokio::spawn(work(handle)).await {
                Ok(Ok(result)) => Ok(result),
                Ok(Err(error)) => Err(error.to_string()),
                Err(error) => Err(format!("o job parou sem terminar: {error}")),
            };
            if let Some(job) = manager.inner.jobs.finish(id, outcome) {
                manager.publish(BusMessage::JobChanged(job));
            }
        });
        job
    }

    /// Os jobs em andamento e os terminados recentes, mais novos primeiro.
    pub fn jobs(&self) -> Vec<Job> {
        self.inner.jobs.list()
    }

    pub fn job(&self, id: Uuid) -> Result<Job> {
        self.inner.jobs.get(id).ok_or(ManagerError::JobNotFound(id))
    }

    /// Pede o cancelamento; o trabalho para no próximo ponto seguro.
    pub fn cancel_job(&self, id: Uuid) -> Result<Job> {
        let job = self.inner.jobs.request_cancel(id).map_err(|e| match e {
            CancelError::NotFound => ManagerError::JobNotFound(id),
            CancelError::Finished => ManagerError::Conflict("o job já terminou".into()),
            CancelError::NotCancellable => ManagerError::Invalid("este job não pode ser cancelado".into()),
        })?;
        self.publish(BusMessage::JobChanged(job.clone()));
        Ok(job)
    }

    pub(crate) fn update_job(&self, id: Uuid, force: bool, change: impl FnOnce(&mut Job)) {
        match self.inner.jobs.update(id, force, change) {
            Update::Publish(job) => self.publish(BusMessage::JobChanged(*job)),
            Update::Later(delay) => {
                let manager = self.clone();
                // Sem runtime (testes síncronos) a mudança sai no fim do job.
                if let Ok(runtime) = tokio::runtime::Handle::try_current() {
                    runtime.spawn(async move {
                        tokio::time::sleep(delay).await;
                        if let Some(job) = manager.inner.jobs.flush(id) {
                            manager.publish(BusMessage::JobChanged(job));
                        }
                    });
                }
            }
            Update::Nothing => {}
        }
    }
}
