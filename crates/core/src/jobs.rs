//! Jobs (decisão 0017): operações finitas pedidas pelo usuário que rodam em segundo plano, fora da
//! requisição que as pediu. O registro é do daemon, vive só na memória e publica cada mudança no
//! barramento (`BusMessage::JobChanged`); o app só acompanha pelo cache.
//!
//! # Regras
//!
//! - **Quem é job:** operação que o usuário pediu, que termina sozinha e que pode demorar, custa dinheiro
//!   ou deve continuar sem a tela aberta (resumo, panorama, benchmarks, varrer sessões, recalcular uso).
//!   Tarefas, serviços, terminais e os seguidores internos do daemon **não** viram job.
//! - **Um por `kind` e `target`:** pedir de novo o que já está rodando devolve o job em andamento
//!   ([`crate::Manager::start_job`]), em vez de erro.
//! - **Validação antes:** quem inicia confere o pedido (chave configurada, alvo existente) antes de abrir o
//!   job, para o erro comum voltar na resposta da rota e não virar um job que falha na hora.
//! - **Resultado:** o efeito durável fica onde sempre esteve (diário, cache dos benchmarks, histórico de
//!   uso); o job guarda só uma referência ou um resumo pequeno em `result`.
//! - **Cancelar é cooperativo:** o trabalho confere [`JobHandle::check_cancelled`] nos pontos seguros dele.
//!   Erro depois de um pedido de cancelamento conta como `cancelled`. Job sem ponto seguro nasce com
//!   `cancellable: false` e recusa o pedido.
//! - **Visibilidade:** `scope` (fora do JSON) é o escopo da API exigido para ver o job; `None` é só do token
//!   mestre. O daemon filtra a lista e o WebSocket por ele.
//! - **Retenção:** os terminados ficam por [`KEEP_FINISHED_FOR`], até [`MAX_FINISHED`]. Reiniciar o daemon
//!   perde tudo, inclusive o que rodava; o que já foi gravado pelo trabalho continua gravado.
//! - **Progresso:** mensagens de progresso e custo saem no máximo a cada [`PROGRESS_INTERVAL`] por job;
//!   início, pedido de cancelamento e fim saem sempre.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

/// Quanto tempo um job terminado continua na lista.
pub const KEEP_FINISHED_FOR: Duration = Duration::from_secs(24 * 60 * 60);
/// Quantos jobs terminados a lista guarda no máximo.
pub const MAX_FINISHED: usize = 50;
/// Intervalo mínimo entre duas mensagens de progresso de um mesmo job.
pub const PROGRESS_INTERVAL: Duration = Duration::from_millis(400);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum JobStatus {
    Running,
    Done,
    Failed,
    Cancelled,
}

impl JobStatus {
    pub fn is_finished(self) -> bool {
        self != JobStatus::Running
    }
}

/// Andamento de um job: o passo atual de um total conhecido e um rótulo curto (dado, não texto de tela).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct JobProgress {
    pub step: u32,
    pub total: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub label: Option<String>,
}

/// Uma operação em segundo plano.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct Job {
    pub id: Uuid,
    /// O que é, com o assunto antes do ponto: `journal.summary`, `benchmarks.refresh`...
    pub kind: String,
    /// Sobre o que é, em texto (a chave da origem do diário, por exemplo). Vazio quando a operação é única.
    pub target: String,
    /// Nome legível do alvo (título da tarefa, nome do projeto), quando quem iniciou sabe.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub subject: Option<String>,
    pub status: JobStatus,
    pub started_at: DateTime<Utc>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub finished_at: Option<DateTime<Utc>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub progress: Option<JobProgress>,
    /// Custo em dólares até agora.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub cost_usd: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub error: Option<String>,
    /// Referência ao efeito (id da entrada do diário) ou um resumo pequeno dele.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional, type = "unknown")]
    pub result: Option<Value>,
    pub cancellable: bool,
    /// O usuário pediu para cancelar e o trabalho ainda não chegou a um ponto seguro.
    #[serde(default)]
    pub cancel_requested: bool,
    /// Escopo da API exigido para ver o job; `None` é só do token mestre. Não vai no JSON.
    #[serde(skip)]
    #[ts(skip)]
    pub scope: Option<String>,
}

/// O que identifica e descreve um job novo.
#[derive(Debug, Clone, Default)]
pub struct JobSpec {
    pub kind: String,
    pub target: String,
    pub subject: Option<String>,
    pub cancellable: bool,
    pub scope: Option<String>,
}

impl JobSpec {
    pub fn new(kind: impl Into<String>, target: impl Into<String>) -> Self {
        Self { kind: kind.into(), target: target.into(), ..Self::default() }
    }

    pub fn subject(mut self, subject: impl Into<String>) -> Self {
        self.subject = Some(subject.into());
        self
    }

    pub fn cancellable(mut self) -> Self {
        self.cancellable = true;
        self
    }
}

struct Entry {
    job: Job,
    cancel: Arc<AtomicBool>,
    last_publish: Instant,
    /// Há mudança segurada pelo intervalo, com uma publicação adiada já marcada.
    flush_scheduled: bool,
}

/// O registro. Fica no `Manager`; quem publica no barramento é ele.
#[derive(Default)]
pub(crate) struct Jobs {
    entries: Mutex<HashMap<Uuid, Entry>>,
}

/// O que mudou num registro, para o `Manager` publicar fora da trava.
pub(crate) enum Started {
    New(Job, Arc<AtomicBool>),
    Existing(Job),
}

impl Jobs {
    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<Uuid, Entry>> {
        self.entries.lock().unwrap_or_else(|p| p.into_inner())
    }

    pub(crate) fn start(&self, spec: JobSpec) -> Started {
        let mut entries = self.lock();
        prune(&mut entries);
        if let Some(entry) = entries
            .values()
            .find(|e| e.job.status == JobStatus::Running && e.job.kind == spec.kind && e.job.target == spec.target)
        {
            return Started::Existing(entry.job.clone());
        }
        let job = Job {
            id: Uuid::new_v4(),
            kind: spec.kind,
            target: spec.target,
            subject: spec.subject,
            status: JobStatus::Running,
            started_at: Utc::now(),
            finished_at: None,
            progress: None,
            cost_usd: None,
            error: None,
            result: None,
            cancellable: spec.cancellable,
            cancel_requested: false,
            scope: spec.scope,
        };
        let cancel = Arc::new(AtomicBool::new(false));
        entries.insert(job.id, Entry { job: job.clone(), cancel: cancel.clone(), last_publish: Instant::now(), flush_scheduled: false });
        Started::New(job, cancel)
    }

    /// Mais novos primeiro.
    pub(crate) fn list(&self) -> Vec<Job> {
        let mut entries = self.lock();
        prune(&mut entries);
        let mut jobs: Vec<Job> = entries.values().map(|e| e.job.clone()).collect();
        jobs.sort_by(|a, b| b.started_at.cmp(&a.started_at).then(b.id.cmp(&a.id)));
        jobs
    }

    pub(crate) fn get(&self, id: Uuid) -> Option<Job> {
        self.lock().get(&id).map(|e| e.job.clone())
    }

    /// Muda o job e diz se a mudança sai agora, se precisa de uma publicação adiada (segurada pelo
    /// intervalo do progresso) ou se nada sai. `force` ignora o intervalo.
    pub(crate) fn update(&self, id: Uuid, force: bool, change: impl FnOnce(&mut Job)) -> Update {
        let mut entries = self.lock();
        let Some(entry) = entries.get_mut(&id) else { return Update::Nothing };
        if entry.job.status.is_finished() {
            return Update::Nothing;
        }
        change(&mut entry.job);
        if !force && entry.last_publish.elapsed() < PROGRESS_INTERVAL {
            if entry.flush_scheduled {
                return Update::Nothing;
            }
            entry.flush_scheduled = true;
            return Update::Later(PROGRESS_INTERVAL.saturating_sub(entry.last_publish.elapsed()));
        }
        entry.last_publish = Instant::now();
        entry.flush_scheduled = false;
        Update::Publish(Box::new(entry.job.clone()))
    }

    /// A publicação adiada: o estado atual, se o job ainda roda e a mudança não saiu por outro caminho.
    pub(crate) fn flush(&self, id: Uuid) -> Option<Job> {
        let mut entries = self.lock();
        let entry = entries.get_mut(&id)?;
        if !entry.flush_scheduled || entry.job.status.is_finished() {
            return None;
        }
        entry.flush_scheduled = false;
        entry.last_publish = Instant::now();
        Some(entry.job.clone())
    }

    /// Fecha o job. Erro depois de um pedido de cancelamento vira `cancelled`.
    pub(crate) fn finish(&self, id: Uuid, outcome: Result<Option<Value>, String>) -> Option<Job> {
        let mut entries = self.lock();
        let entry = entries.get_mut(&id)?;
        let job = &mut entry.job;
        job.finished_at = Some(Utc::now());
        match outcome {
            Ok(result) => {
                job.status = JobStatus::Done;
                job.result = result;
            }
            Err(_) if entry.cancel.load(Ordering::SeqCst) => job.status = JobStatus::Cancelled,
            Err(error) => {
                job.status = JobStatus::Failed;
                job.error = Some(error);
            }
        }
        let job = job.clone();
        prune(&mut entries);
        Some(job)
    }

    pub(crate) fn request_cancel(&self, id: Uuid) -> Result<Job, CancelError> {
        let mut entries = self.lock();
        let entry = entries.get_mut(&id).ok_or(CancelError::NotFound)?;
        if entry.job.status.is_finished() {
            return Err(CancelError::Finished);
        }
        if !entry.job.cancellable {
            return Err(CancelError::NotCancellable);
        }
        entry.cancel.store(true, Ordering::SeqCst);
        entry.job.cancel_requested = true;
        entry.last_publish = Instant::now();
        entry.flush_scheduled = false;
        Ok(entry.job.clone())
    }
}

pub(crate) enum Update {
    Publish(Box<Job>),
    Later(Duration),
    Nothing,
}

#[derive(Debug)]
pub(crate) enum CancelError {
    NotFound,
    Finished,
    NotCancellable,
}

/// Tira os terminados velhos e, passando de [`MAX_FINISHED`], os mais antigos.
fn prune(entries: &mut HashMap<Uuid, Entry>) {
    let now = Utc::now();
    let keep = chrono::Duration::from_std(KEEP_FINISHED_FOR).unwrap_or(chrono::Duration::MAX);
    entries.retain(|_, e| e.job.finished_at.is_none_or(|at| now - at < keep));
    let mut finished: Vec<(DateTime<Utc>, Uuid)> =
        entries.values().filter_map(|e| e.job.finished_at.map(|at| (at, e.job.id))).collect();
    if finished.len() > MAX_FINISHED {
        finished.sort();
        for (_, id) in &finished[..finished.len() - MAX_FINISHED] {
            entries.remove(id);
        }
    }
}

/// O que o trabalho de um job recebe: progresso, custo e o pedido de cancelamento.
#[derive(Clone)]
pub struct JobHandle {
    pub(crate) id: Uuid,
    pub(crate) cancel: Arc<AtomicBool>,
    pub(crate) manager: crate::Manager,
}

impl JobHandle {
    pub fn id(&self) -> Uuid {
        self.id
    }

    /// Passo `step` de `total`, com um rótulo opcional.
    pub fn progress(&self, step: u32, total: u32, label: Option<String>) {
        self.manager.update_job(self.id, false, |job| job.progress = Some(JobProgress { step, total, label }));
    }

    /// O custo acumulado até agora.
    pub fn cost(&self, cost_usd: Option<f64>) {
        self.manager.update_job(self.id, false, |job| job.cost_usd = cost_usd);
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancel.load(Ordering::SeqCst)
    }

    /// Erro se o usuário pediu para cancelar: chame nos pontos seguros e devolva o erro com `?`.
    pub fn check_cancelled(&self) -> crate::manager::Result<()> {
        if self.is_cancelled() {
            return Err(crate::ManagerError::Invalid("cancelado pelo usuário".into()));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn finished_at(jobs: &Jobs, id: Uuid, ago: chrono::Duration) {
        let mut entries = jobs.lock();
        let entry = entries.get_mut(&id).unwrap();
        entry.job.status = JobStatus::Done;
        entry.job.finished_at = Some(Utc::now() - ago);
    }

    #[test]
    fn o_mesmo_kind_e_alvo_devolve_o_job_em_andamento() {
        let jobs = Jobs::default();
        let Started::New(first, _) = jobs.start(JobSpec::new("journal.summary", "task:1")) else { panic!() };
        let Started::Existing(again) = jobs.start(JobSpec::new("journal.summary", "task:1")) else { panic!() };
        assert_eq!(again.id, first.id);
        assert!(matches!(jobs.start(JobSpec::new("journal.summary", "task:2")), Started::New(..)));
        jobs.finish(first.id, Ok(None));
        assert!(matches!(jobs.start(JobSpec::new("journal.summary", "task:1")), Started::New(..)));
    }

    #[test]
    fn erro_depois_do_pedido_de_cancelar_vira_cancelado() {
        let jobs = Jobs::default();
        let Started::New(job, _) = jobs.start(JobSpec::new("a", "").cancellable()) else { panic!() };
        assert!(jobs.request_cancel(job.id).unwrap().cancel_requested);
        let done = jobs.finish(job.id, Err("cancelado".into())).unwrap();
        assert_eq!(done.status, JobStatus::Cancelled);
        assert_eq!(done.error, None);
        assert!(matches!(jobs.request_cancel(job.id), Err(CancelError::Finished)));
    }

    #[test]
    fn job_sem_ponto_seguro_recusa_cancelar() {
        let jobs = Jobs::default();
        let Started::New(job, _) = jobs.start(JobSpec::new("a", "")) else { panic!() };
        assert!(matches!(jobs.request_cancel(job.id), Err(CancelError::NotCancellable)));
        assert_eq!(jobs.finish(job.id, Err("falhou".into())).unwrap().status, JobStatus::Failed);
    }

    #[test]
    fn progresso_respeita_o_intervalo_e_o_fim_nao_muda_mais() {
        let jobs = Jobs::default();
        let Started::New(job, _) = jobs.start(JobSpec::new("a", "")) else { panic!() };
        assert!(matches!(jobs.update(job.id, false, |j| j.cost_usd = Some(1.0)), Update::Later(_)));
        // A segunda mudança segurada usa a mesma publicação adiada.
        assert!(matches!(jobs.update(job.id, false, |j| j.cost_usd = Some(1.5)), Update::Nothing));
        assert_eq!(jobs.flush(job.id).unwrap().cost_usd, Some(1.5));
        assert!(jobs.flush(job.id).is_none());
        assert!(matches!(jobs.update(job.id, true, |j| j.cost_usd = Some(2.0)), Update::Publish(_)));
        jobs.finish(job.id, Ok(None));
        assert!(matches!(jobs.update(job.id, true, |j| j.cost_usd = Some(3.0)), Update::Nothing));
    }

    #[test]
    fn terminados_velhos_ou_demais_saem_da_lista() {
        let jobs = Jobs::default();
        let Started::New(old, _) = jobs.start(JobSpec::new("a", "velho")) else { panic!() };
        finished_at(&jobs, old.id, chrono::Duration::hours(25));
        for i in 0..MAX_FINISHED + 3 {
            let Started::New(job, _) = jobs.start(JobSpec::new("a", i.to_string())) else { panic!() };
            finished_at(&jobs, job.id, chrono::Duration::seconds(i as i64));
        }
        let Started::New(running, _) = jobs.start(JobSpec::new("a", "rodando")) else { panic!() };
        let list = jobs.list();
        assert_eq!(list.len(), MAX_FINISHED + 1);
        assert!(list.iter().any(|j| j.id == running.id));
        assert!(!list.iter().any(|j| j.id == old.id));
    }
}
