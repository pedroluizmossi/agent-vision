//! Os commits que este central leva às máquinas e busca delas, para os passos de workflow (ADR 0130).
//!
//! # Regras
//!
//! - **O que trocar é do motor** ([`Desk`]): ele diz a próxima troca e recebe como ela acabou. Aqui ficam a ligação, os pedaços e as esperas.
//! - **Um laço por ligação, à parte dos outros** ([`Machines::keep_code`]), com um pedido de cada vez e pedaços pequenos: a fila das tarefas, os pings e a
//!   conversa passam entre um pedaço e outro. Ele acorda com `WorkflowRunChanged` e sempre que a máquina liga.
//! - **Cair não é recusa.** Ligação perdida, prazo e máquina ocupada são [`CodeOutcome::Later`]: a troca espera cada vez mais, e as outras passam na frente. Uma
//!   falha interna também, até [`MAX_TRIES`] vezes. O resto é [`CodeOutcome::Refused`], com um texto para quem lê a execução.
//! - **A transferência continua de onde parou** ([`Held`]), também noutra ligação. Ela fica em memória e num temporário: reiniciar qualquer um dos lados a
//!   recomeça, e repetir não estraga nada.
//! - **Nada do que a máquina manda é confiável**: os tamanhos têm teto antes de gravar, e o pacote só entra no projeto depois de conferido e de se ver que o
//!   trabalho parte do commit enviado (`av_core::git::pack`).

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use av_core::git::{GitError, is_full_sha, pack};
use av_core::manager::{CodeJob, CodeKey, CodeOutcome};
use av_core::remote::{
    CODE_CHUNK, CODE_SLICE, CodeChunk, CodeGetParams, CodeHave, CodeHaveParams, CodePack, CodePackParams, CodePut, CodePutParams, code, method,
};
use av_core::store::RemoteSource;
use av_core::{BusMessage, Manager, ManagerError};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde::Serialize;
use serde::de::DeserializeOwned;
use tokio::sync::broadcast;
use tokio::time::Instant;
use uuid::Uuid;

use super::Machines;
use super::remote::{Failed, Session, UNEXPECTED, ask, reason};
use crate::routes::blocking;

/// Quanto se espera por um pedido: empacotar e conferir um projeto grande demora. A máquina que sumiu é percebida antes, pelos pings.
const WAIT: Duration = Duration::from_secs(5 * 60);
/// Falhas internas até a troca parar de ser repetida.
const MAX_TRIES: u32 = 5;
/// Pedaços seguidos sem avanço até a troca esperar.
const MAX_STALLS: u32 = 3;
/// Quanto uma transferência parada fica guardada.
const KEEP: Duration = Duration::from_secs(60 * 60);
/// De quanto em quanto tempo os dois lados largam as esquecidas.
const SWEEP: Duration = Duration::from_secs(10 * 60);

/// Quem decide as trocas: o motor dos workflows. Os testes da ligação põem outro no lugar.
pub(crate) trait Desk: Send + Sync {
    fn next(&self, source: RemoteSource, skip: &HashSet<CodeKey>) -> Result<Option<CodeJob>, ManagerError>;
    fn done(&self, source: RemoteSource, key: &CodeKey, outcome: CodeOutcome) -> Result<(), ManagerError>;
    fn subscribe(&self) -> broadcast::Receiver<BusMessage>;
}

impl Desk for Manager {
    fn next(&self, source: RemoteSource, skip: &HashSet<CodeKey>) -> Result<Option<CodeJob>, ManagerError> {
        self.code_next(source, skip)
    }

    fn done(&self, source: RemoteSource, key: &CodeKey, outcome: CodeOutcome) -> Result<(), ManagerError> {
        self.code_done(source, key, outcome)
    }

    fn subscribe(&self) -> broadcast::Receiver<BusMessage> {
        Manager::subscribe(self)
    }
}

/// O [`Desk`] dos testes, em `Tuning`. `None`: o motor.
#[derive(Clone, Default)]
pub(crate) struct DeskChoice(pub(crate) Option<Arc<dyn Desk>>);

impl std::fmt::Debug for DeskChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(if self.0.is_some() { "de teste" } else { "o motor" })
    }
}

/// Uma transferência que pode continuar.
#[derive(Clone)]
enum Held {
    Going { tip: String, transfer: Uuid, pack: Arc<pack::Pack> },
    Coming { task: Uuid, pack: CodePack, partial: Arc<Mutex<pack::Partial>> },
}

/// As transferências abertas, por máquina e troca.
#[derive(Default)]
pub(super) struct Transfers(Mutex<HashMap<(Uuid, CodeKey), (Instant, Held)>>);

impl Transfers {
    fn all(&self) -> std::sync::MutexGuard<'_, HashMap<(Uuid, CodeKey), (Instant, Held)>> {
        self.0.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn find(&self, at: &(Uuid, CodeKey)) -> Option<Held> {
        let mut all = self.all();
        let (used, held) = all.get_mut(at)?;
        *used = Instant::now();
        Some(held.clone())
    }

    fn keep(&self, at: (Uuid, CodeKey), held: Held) {
        self.sweep();
        self.all().insert(at, (Instant::now(), held));
    }

    fn drop(&self, at: &(Uuid, CodeKey)) {
        self.all().remove(at);
    }

    pub(super) fn sweep(&self) {
        self.all().retain(|_, (used, _)| used.elapsed() < KEEP);
    }
}

/// Por que uma troca parou.
#[derive(Debug)]
enum Stop {
    /// A ligação acabou.
    Gone,
    Later(String),
    /// Uma falha interna daqui ou de lá: pode passar, ou não.
    Broken(String),
    Refused(String),
}

impl From<Failed> for Stop {
    fn from(failed: Failed) -> Self {
        match failed {
            Failed::Offline => Self::Gone,
            Failed::Timeout => Self::Later("a máquina não respondeu a tempo; a troca de commits será repetida".into()),
            Failed::Refused(e) if e.code == code::BUSY => Self::Later(reason(&e)),
            Failed::Refused(e) if e.code == code::INTERNAL => Self::Broken(reason(&e)),
            Failed::Refused(e) => Self::Refused(format!("a máquina recusou a troca de commits: {}", reason(&e))),
        }
    }
}

impl From<GitError> for Stop {
    fn from(e: GitError) -> Self {
        match e {
            GitError::Other(e) => broken(&e),
            refused => Self::Refused(refused.to_string()),
        }
    }
}

impl From<ManagerError> for Stop {
    fn from(e: ManagerError) -> Self {
        broken(&e.into())
    }
}

fn broken(e: &anyhow::Error) -> Stop {
    tracing::warn!("máquinas: uma troca de commits falhou aqui: {e:#}");
    Stop::Broken("este computador não conseguiu ler ou gravar os commits; o motivo está no log do daemon".into())
}

fn refused(why: impl Into<String>) -> Stop {
    Stop::Refused(why.into())
}

async fn call<T: DeserializeOwned>(s: &Session, method: &'static str, params: impl Serialize) -> Result<T, Stop> {
    let params = serde_json::to_value(params).map_err(|e| broken(&e.into()))?;
    serde_json::from_value(ask(&s.ask, method, params, WAIT).await?).map_err(|_| refused(UNEXPECTED))
}

/// A espera de uma troca que não deu.
struct Waiting {
    until: Instant,
    wait: Duration,
    broken: u32,
}

impl Machines {
    fn desk(&self) -> Arc<dyn Desk> {
        self.tuning.desk.0.clone().unwrap_or_else(|| Arc::new(self.manager.clone()))
    }

    /// Git e disco fora do runtime. O que começou termina, mesmo se a ligação cair.
    async fn local<T: Send + 'static>(&self, work: impl FnOnce() -> Result<T, GitError> + Send + 'static) -> Result<T, Stop> {
        Ok(blocking(&self.manager, move |_| Ok(work())).await??)
    }

    /// Larga de tempos em tempos as transferências esquecidas dos dois lados.
    pub(super) fn sweep_code(self: &Arc<Self>) {
        let this = self.clone();
        self.spawn(async move {
            loop {
                tokio::select! {
                    _ = this.stop.cancelled() => return,
                    _ = tokio::time::sleep(SWEEP) => {}
                }
                this.code.sweep();
                this.manager.sweep_code();
            }
        });
    }

    /// Enquanto a ligação estiver de pé.
    pub(super) async fn keep_code(self: &Arc<Self>, s: &Session) {
        let (source, desk) = (s.source, self.desk());
        let mut bus = desk.subscribe();
        let mut waiting: HashMap<CodeKey, Waiting> = HashMap::new();
        loop {
            let now = Instant::now();
            let skip: HashSet<CodeKey> = waiting.iter().filter(|(_, w)| w.until > now).map(|(key, _)| key.clone()).collect();
            let (at, skipped) = (desk.clone(), skip.clone());
            let next = blocking(&self.manager, move |_| at.next(source, &skipped)).await;
            let job = match next {
                Ok(Some(job)) => job,
                Ok(None) => {
                    // As que já podiam sair e não vieram não existem mais.
                    waiting.retain(|key, _| skip.contains(key));
                    woken(&mut bus, waiting.values().map(|w| w.until).min()).await;
                    continue;
                }
                Err(e) => {
                    tracing::error!("máquinas: as trocas de commits não foram lidas: {e:#}");
                    woken(&mut bus, Some(Instant::now() + self.tuning.retry_max)).await;
                    continue;
                }
            };
            let key = job.key().clone();
            let (stop, mut outcome) = match self.trade(s, job).await {
                Ok(done) => (None, done),
                Err(stop) => {
                    let outcome = match &stop {
                        Stop::Gone => CodeOutcome::Later("a ligação com a máquina caiu; a troca de commits continua quando ela voltar".into()),
                        Stop::Later(why) | Stop::Broken(why) => CodeOutcome::Later(why.clone()),
                        Stop::Refused(why) => CodeOutcome::Refused(why.clone()),
                    };
                    (Some(stop), outcome)
                }
            };
            let before = waiting.get(&key);
            let broken = before.map_or(0, |w| w.broken) + u32::from(matches!(stop, Some(Stop::Broken(_))));
            if broken >= MAX_TRIES && let CodeOutcome::Later(why) = outcome {
                outcome = CodeOutcome::Refused(why);
            }
            let wait = before.map_or(self.tuning.retry_min, |w| (w.wait * 2).min(self.tuning.retry_max));
            let again = Waiting { until: Instant::now() + wait, wait, broken };
            let mut settled = !matches!(outcome, CodeOutcome::Later(_));
            if settled {
                self.code.drop(&(source.machine, key.clone()));
            }
            let (at, done) = (desk.clone(), key.clone());
            if let Err(e) = blocking(&self.manager, move |_| at.done(source, &done, outcome)).await {
                tracing::error!("máquinas: o fim de uma troca de commits não foi gravado: {e:#}");
                settled = false;
            }
            if matches!(stop, Some(Stop::Gone)) {
                return;
            }
            if settled {
                waiting.remove(&key);
            } else {
                waiting.insert(key, again);
            }
        }
    }

    async fn trade(&self, s: &Session, job: CodeJob) -> Result<CodeOutcome, Stop> {
        let at = (s.source.machine, job.key().clone());
        match job {
            CodeJob::Send { project, remote_project, tip, .. } => self.send(s, at, project, remote_project, tip).await,
            CodeJob::Receive { project, task, base, .. } => self.receive(s, at, project, task, base).await,
        }
    }

    // ------------------------------------------------------------------------------- a ida

    async fn send(&self, s: &Session, at: (Uuid, CodeKey), project: PathBuf, remote_project: Uuid, tip: String) -> Result<CodeOutcome, Stop> {
        let (transfer, pack) = match self.code.find(&at) {
            Some(Held::Going { tip: held, transfer, pack }) if held == tip => (transfer, pack),
            _ => {
                let known = self.common(s, &project, remote_project, &tip).await?;
                if known.contains(&tip) {
                    // Já está lá: só se confirma, e a máquina o guarda.
                    let params = CodePutParams {
                        project_id: remote_project, transfer: Uuid::new_v4(), tip, size: 0, sha256: String::new(), offset: 0, data: String::new(),
                    };
                    let put: CodePut = call(s, method::CODE_PUT, params).await?;
                    return if put.done { Ok(CodeOutcome::Sent) } else { Err(refused(UNEXPECTED)) };
                }
                let (dir, limit) = self.manager.code_transfers();
                let asked = tip.clone();
                let pack = Arc::new(self.local(move || pack::build(&project, &dir, &asked, &known, limit)).await?);
                let transfer = Uuid::new_v4();
                self.code.keep(at.clone(), Held::Going { tip: tip.clone(), transfer, pack: pack.clone() });
                (transfer, pack)
            }
        };
        let piece = |offset: u64, data: Vec<u8>| CodePutParams {
            project_id: remote_project,
            transfer,
            tip: tip.clone(),
            size: pack.size,
            sha256: pack.sha256.clone(),
            offset,
            data: STANDARD.encode(data),
        };
        // Um pedaço vazio abre a transferência, ou diz onde ela parou.
        let mut put: CodePut = call(s, method::CODE_PUT, piece(0, Vec::new())).await?;
        let mut stalls = 0;
        while !put.done {
            let offset = put.received;
            if offset > pack.size {
                return Err(refused(UNEXPECTED));
            }
            let from = pack.clone();
            let data = self.local(move || Ok(from.slice(offset, CODE_SLICE)?)).await?;
            put = call(s, method::CODE_PUT, piece(offset, data)).await?;
            stalls = if put.received > offset { 0 } else { stalls + 1 };
            if stalls >= MAX_STALLS {
                return Err(Stop::Later("a máquina não está recebendo os commits; a troca será repetida".into()));
            }
            // Mantém viva a transferência que anda.
            self.code.find(&at);
        }
        Ok(CodeOutcome::Sent)
    }

    /// Os commits de `tip` que o projeto de lá tem.
    async fn common(&self, s: &Session, project: &std::path::Path, remote_project: Uuid, tip: &str) -> Result<Vec<String>, Stop> {
        for whole in [false, true] {
            let (project, tip) = (project.to_owned(), tip.to_owned());
            let commits = self.local(move || if whole { pack::spread(&project, &tip) } else { pack::recent(&project, &tip) }).await?;
            let have: CodeHave = call(s, method::CODE_HAVE, CodeHaveParams { project_id: remote_project, commits: commits.clone() }).await?;
            let known: Vec<String> = commits.into_iter().filter(|sha| have.known.contains(sha)).collect();
            if !known.is_empty() {
                return Ok(known);
            }
        }
        Err(refused(
            "o projeto daqui e o da máquina não têm nenhum commit em comum: confira se são o mesmo repositório, e se o da máquina está atualizado",
        ))
    }

    // ------------------------------------------------------------------------------ a volta

    async fn receive(&self, s: &Session, at: (Uuid, CodeKey), project: PathBuf, task: Uuid, base: String) -> Result<CodeOutcome, Stop> {
        let (dir, limit) = self.manager.code_transfers();
        let (pack, partial) = match self.code.find(&at) {
            Some(Held::Coming { task: held, pack, partial }) if held == task => (pack, partial),
            _ => {
                let (from, start) = (project.clone(), base.clone());
                let have = self.local(move || pack::held(&from, &start)).await?;
                let mut pack: CodePack = call(s, method::CODE_PACK, CodePackParams { task_id: task, have }).await?;
                if !is_full_sha(&pack.tip) {
                    return Err(refused(UNEXPECTED));
                }
                pack.tip.make_ascii_lowercase();
                if pack.size > limit {
                    let (size, limit) = (pack.size.div_ceil(1024 * 1024), limit / (1024 * 1024));
                    return Err(refused(format!("o trabalho da máquina tem {size} MB e passa do limite de {limit} MB deste computador (AV_REMOTE_CODE_MB)")));
                }
                let partial = Arc::new(Mutex::new(self.local(move || Ok(pack::Partial::new_in(&dir)?)).await?));
                if pack.size > 0 {
                    self.code.keep(at.clone(), Held::Coming { task, pack: pack.clone(), partial: partial.clone() });
                }
                (pack, partial)
            }
        };
        let received = |partial: &Mutex<pack::Partial>| partial.lock().unwrap_or_else(|p| p.into_inner()).received();
        let get = |offset: u64| CodeGetParams { task_id: task, transfer: pack.transfer, offset };
        let begun = received(&partial);
        loop {
            let offset = received(&partial);
            if offset >= pack.size {
                break;
            }
            let chunk: CodeChunk = match call(s, method::CODE_GET, get(offset)).await {
                Ok(chunk) => chunk,
                Err(stop) => {
                    // Sem nenhum pedaço com a ligação de pé, o pacote de lá não existe mais: a próxima vez pede outro.
                    if offset == begun && !matches!(stop, Stop::Gone) {
                        self.code.drop(&at);
                    }
                    return Err(stop);
                }
            };
            let data = STANDARD.decode(&chunk.data).ok().filter(|data| !data.is_empty() && data.len() <= CODE_CHUNK && data.len() as u64 <= pack.size - offset);
            let Some(data) = data else {
                return Err(refused(UNEXPECTED));
            };
            let into = partial.clone();
            let appended = self.local(move || {
                let mut partial = into.lock().unwrap_or_else(|p| p.into_inner());
                // A ligação de antes ainda gravava este pedaço.
                if partial.received() == offset {
                    partial.append(&data)?;
                }
                Ok(())
            });
            if let Err(stop) = appended.await {
                self.code.drop(&at);
                return Err(stop);
            }
            self.code.find(&at);
        }
        let (announced, tip) = (pack.clone(), pack.tip.clone());
        let stored = self.local(move || {
            let partial = partial.lock().unwrap_or_else(|p| p.into_inner());
            let expected = pack::Expected { tip: &announced.tip, size: announced.size, sha256: &announced.sha256, base: Some(&base), limit };
            pack::check(&project, (announced.size > 0).then_some(&*partial), expected)?.store()
        });
        if let Err(stop) = stored.await {
            self.code.drop(&at);
            return Err(stop);
        }
        if pack.size > 0 {
            // A máquina já pode apagar o pacote. Se ela não souber, ele vence sozinho.
            let _: Result<CodeChunk, Stop> = call(s, method::CODE_GET, get(pack.size)).await;
        }
        Ok(CodeOutcome::Received { tip })
    }
}

/// Até o motor mudar algo ou chegar a hora.
async fn woken(bus: &mut broadcast::Receiver<BusMessage>, at: Option<Instant>) {
    let changed = async {
        loop {
            match bus.recv().await {
                Ok(BusMessage::WorkflowRunChanged { .. }) | Err(broadcast::error::RecvError::Lagged(_)) => return,
                Ok(_) => {}
                // O daemon está parando: quem encerra o laço é a ligação.
                Err(broadcast::error::RecvError::Closed) => std::future::pending().await,
            }
        }
    };
    let timer = async {
        match at {
            Some(at) => tokio::time::sleep_until(at).await,
            None => std::future::pending().await,
        }
    };
    tokio::select! {
        _ = changed => {}
        _ = timer => {}
    }
}
