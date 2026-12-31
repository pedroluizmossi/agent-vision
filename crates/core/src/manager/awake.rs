//! Acompanha as tarefas e segura o pedido para o computador não dormir. As regras do pedido estão em [`crate::awake`].
//!
//! - **Só o `serve` do daemon liga** ([`Manager::run_awake`]); sem ele, nos testes inclusive, nada é pedido ao sistema.
//! - **Quem trabalha sai do barramento.** O banco só é lido na subida e quando o barramento perde mensagens. A cada
//!   [`Pace::check`], e só com trabalho, confere a energia, se o pedido segue de pé e tira quem saiu de `running`.
//! - **O pedido espera [`Pace::grace`] para sair**, para não ligar e desligar entre dois turnos seguidos.
//! - **Turno no terminal** (ADR 0019) fica `running` enquanto o terminal está aberto, também com a CLI parada: ele conta
//!   só até [`Pace::terminal_quiet`] depois da última coisa que a CLI gravou.
//! - `question_wait` segura o turno à espera do usuário sem mudar a tarefa: [`Shared::awaiting`] diz quem está nele. Quem está num
//!   `wait` também não conta: as subtarefas contam por si, e uma parada no usuário não segura o computador por ela.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::sync::broadcast::error::RecvError;
use tokio::sync::{Notify, watch};
use tokio::time::Instant;
use uuid::Uuid;

use super::{Manager, Result};
use crate::awake::{AwakeSettings, AwakeState, AwakeStatus, Hold, HoldError, Power, SleepPort, decide, works};
use crate::model::{BusMessage, TaskStatus};
use crate::store::off_runtime;

const KEY: &str = "awake";
/// Quanto quem salvou a escolha espera ela valer, para a resposta já trazer o estado novo.
const APPLY_WAIT: Duration = Duration::from_secs(8);

/// Os prazos do acompanhamento; os testes usam outros.
#[derive(Debug, Clone, Copy)]
pub struct Pace {
    pub grace: Duration,
    pub check: Duration,
    pub terminal_quiet: Duration,
}

impl Default for Pace {
    fn default() -> Self {
        Self { grace: Duration::from_secs(10), check: Duration::from_secs(30), terminal_quiet: Duration::from_secs(15 * 60) }
    }
}

/// O que o acompanhamento divide com o resto do `Manager`.
pub(super) struct Shared {
    /// Quantas vezes a escolha foi salva.
    saved: watch::Sender<u64>,
    now: watch::Sender<Now>,
    /// Tarefas num `question_wait`, e quantos. Trava folha.
    awaiting: Mutex<HashMap<Uuid, usize>>,
    awaiting_changed: Notify,
}

#[derive(Clone, PartialEq)]
struct Now {
    state: AwakeState,
    reason: Option<String>,
    /// O [`Shared::saved`] que este estado já leva em conta; `None` com o acompanhamento desligado.
    applied: Option<u64>,
}

impl Default for Shared {
    fn default() -> Self {
        let now = Now { state: AwakeState::Unavailable, reason: None, applied: None };
        Self { saved: watch::channel(0).0, now: watch::channel(now).0, awaiting: Mutex::default(), awaiting_changed: Notify::new() }
    }
}

/// Enquanto vive, a tarefa só espera o usuário.
pub(super) struct AwaitingUser<'a> {
    shared: &'a Shared,
    task: Uuid,
}

impl Shared {
    /// Alguém passou a esperar, ou deixou de esperar, sem a tarefa mudar.
    pub(super) fn recheck(&self) {
        self.awaiting_changed.notify_one();
    }

    pub(super) fn awaiting_user(&self, task: Uuid) -> AwaitingUser<'_> {
        *self.awaiting.lock().unwrap().entry(task).or_default() += 1;
        self.awaiting_changed.notify_one();
        AwaitingUser { shared: self, task }
    }
}

impl Drop for AwaitingUser<'_> {
    fn drop(&mut self) {
        let mut awaiting = self.shared.awaiting.lock().unwrap();
        if let Some(n) = awaiting.get_mut(&self.task) {
            *n -= 1;
            if *n == 0 {
                awaiting.remove(&self.task);
            }
        }
        drop(awaiting);
        self.shared.awaiting_changed.notify_one();
    }
}

impl Manager {
    /// A escolha e o estado de agora.
    pub fn awake(&self) -> Result<AwakeStatus> {
        let settings: AwakeSettings = self.load_setting(KEY)?;
        let now = self.inner.awake.now.borrow().clone();
        let state = if settings.enabled { now.state } else { AwakeState::Off };
        Ok(AwakeStatus { settings, state, reason: now.reason.filter(|_| state == AwakeState::Unavailable) })
    }

    /// Salva a escolha e espera ela valer. Também tenta de novo num sistema que tinha recusado.
    pub async fn set_awake(&self, settings: AwakeSettings) -> Result<AwakeStatus> {
        off_runtime(|| self.save_setting(KEY, &settings))?;
        let shared = &self.inner.awake;
        let mut mine = 0;
        shared.saved.send_modify(|n| {
            *n += 1;
            mine = *n;
        });
        let mut now = shared.now.subscribe();
        // Sem o acompanhamento ligado não há o que esperar.
        let applied = now.wait_for(|now| now.applied.is_none_or(|n| n >= mine));
        let _ = tokio::time::timeout(APPLY_WAIT, applied).await;
        off_runtime(|| self.awake())
    }

    /// Segura e solta o pedido até a task ser abortada, o que também o solta.
    pub async fn run_awake(self, port: Arc<dyn SleepPort>, pace: Pace) {
        let shared = &self.inner.awake;
        let mut bus = self.subscribe();
        let mut saved = shared.saved.subscribe();
        // Quem trabalha, com a hora do último evento.
        let mut tasks: HashMap<Uuid, Instant> = HashMap::new();
        self.reload_working(&mut tasks).await;
        let mut settings = AwakeSettings::default();
        let mut applied = None;
        let mut refused: Option<String> = None;
        // O último pedido não abriu: tenta de novo na conferência seguinte.
        let mut failed: Option<String> = None;
        let mut held: Option<Box<dyn Hold>> = None;
        let mut power = Power::Plugged;
        let mut release_at: Option<Instant> = None;
        let mut check_at: Option<Instant> = None;
        loop {
            let version = *saved.borrow_and_update();
            if applied != Some(version) {
                applied = Some(version);
                settings = off_runtime(|| self.load_setting(KEY)).unwrap_or_default();
                refused = on_port(&port, |port| port.available().err()).await;
                if let Some(reason) = &refused {
                    tracing::warn!("o computador pode dormir com agents trabalhando: {reason}");
                }
                check_at = None;
            }

            let now = Instant::now();
            let due = check_at.is_none_or(|at| now >= at);
            if due {
                // Uma cópia antiga publicada depois do fim do turno não pode segurar o computador para sempre.
                let running = self.inner.running.lock().unwrap();
                tasks.retain(|id, _| running.contains_key(id));
            }
            let busy = self.anyone_works(&tasks, now, pace.terminal_quiet);
            release_at = if busy || held.is_none() { None } else { release_at.or(Some(now + pace.grace)) };
            let working = busy || release_at.is_some_and(|at| now < at);
            if !working {
                check_at = None;
            } else if due {
                power = on_port(&port, |port| port.power()).await;
                check_at = Some(now + pace.check);
                if held.as_mut().is_some_and(|held| !held.alive()) {
                    tracing::warn!("o pedido para o computador não dormir caiu; pedindo de novo");
                    held = None;
                }
            }

            let mut state = decide(working, settings, power);
            if state != AwakeState::Holding {
                held = None;
                failed = None;
            } else if held.is_none() && refused.is_none() && (due || failed.is_none()) {
                let before = failed.take();
                match on_port(&port, |port| port.hold()).await {
                    Ok(hold) => held = Some(hold),
                    Err(error) => {
                        let (HoldError::Refused(reason) | HoldError::Failed(reason)) = &error;
                        if before.as_ref() != Some(reason) {
                            tracing::warn!("o computador pode dormir com agents trabalhando: {reason}");
                        }
                        match error {
                            HoldError::Refused(reason) => refused = Some(reason),
                            HoldError::Failed(reason) => failed = Some(reason),
                        }
                    }
                }
            }
            let reason = refused.clone().or_else(|| failed.clone());
            if reason.is_some() && settings.enabled {
                state = AwakeState::Unavailable;
            }
            let shown = Now { state, reason, applied };
            shared.now.send_if_modified(|now| {
                let changed = *now != shown;
                *now = shown;
                changed
            });

            let timer = [check_at, release_at.filter(|_| held.is_some())].into_iter().flatten().min();
            loop {
                tokio::select! {
                    _ = saved.changed() => {}
                    _ = shared.awaiting_changed.notified() => {}
                    _ = tokio::time::sleep_until(timer.unwrap_or(now)), if timer.is_some() => {}
                    message = bus.recv() => match message {
                        Ok(BusMessage::TaskUpdated(task)) if works(&task) => { tasks.entry(task.id).or_insert_with(Instant::now); }
                        Ok(BusMessage::TaskUpdated(crate::Task { id, .. }) | BusMessage::TaskDeleted(id)) => {
                            if tasks.remove(&id).is_none() {
                                continue;
                            }
                        }
                        Ok(BusMessage::TaskEvent(event)) => match tasks.get_mut(&event.task_id) {
                            Some(at) => *at = Instant::now(),
                            None => continue,
                        },
                        Ok(_) => continue,
                        Err(RecvError::Lagged(_)) => self.reload_working(&mut tasks).await,
                        Err(RecvError::Closed) => return,
                    },
                }
                break;
            }
        }
    }

    /// Relê do banco quem trabalha.
    async fn reload_working(&self, tasks: &mut HashMap<Uuid, Instant>) {
        let manager = self.clone();
        match tokio::task::spawn_blocking(move || manager.inner.store.tasks_with_status(TaskStatus::Running)).await {
            Ok(Ok(running)) => {
                let now = Instant::now();
                *tasks = running.iter().filter(|t| works(t)).map(|t| (t.id, tasks.get(&t.id).copied().unwrap_or(now))).collect();
            }
            Ok(Err(e)) => tracing::warn!("não deu para reler as tarefas em andamento: {e:#}"),
            Err(e) => tracing::error!("a leitura das tarefas em andamento caiu: {e}"),
        }
    }

    fn anyone_works(&self, tasks: &HashMap<Uuid, Instant>, now: Instant, terminal_quiet: Duration) -> bool {
        let terminals = self.inner.terminal_turns.lock().unwrap();
        let awaiting = self.inner.awake.awaiting.lock().unwrap();
        let in_wait = self.inner.in_wait.lock().unwrap();
        tasks.iter().any(|(id, last)| {
            !awaiting.contains_key(id) && !in_wait.contains_key(id) && (!terminals.contains_key(id) || now.duration_since(*last) < terminal_quiet)
        })
    }
}

/// Uma chamada ao sistema, fora do runtime.
async fn on_port<T: Send + 'static>(port: &Arc<dyn SleepPort>, call: impl FnOnce(&dyn SleepPort) -> T + Send + 'static) -> T {
    let port = port.clone();
    match tokio::task::spawn_blocking(move || call(port.as_ref())).await {
        Ok(value) => value,
        Err(e) => std::panic::resume_unwind(e.into_panic()),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};

    use super::*;
    use crate::model::{Task, WaitReason};
    use crate::{AgentKind, Store};

    /// O sistema falso: conta os pedidos feitos e os abertos.
    #[derive(Default)]
    struct Fake {
        refuses: AtomicBool,
        stuck: AtomicBool,
        battery: AtomicBool,
        asked: AtomicUsize,
        open: Arc<AtomicUsize>,
        lost: Arc<AtomicBool>,
    }

    struct FakeHold {
        open: Arc<AtomicUsize>,
        lost: Arc<AtomicBool>,
    }

    impl Hold for FakeHold {
        fn alive(&mut self) -> bool {
            !self.lost.swap(false, SeqCst)
        }
    }

    impl Drop for FakeHold {
        fn drop(&mut self) {
            self.open.fetch_sub(1, SeqCst);
        }
    }

    impl SleepPort for Fake {
        fn available(&self) -> std::result::Result<(), String> {
            Ok(())
        }

        fn hold(&self) -> std::result::Result<Box<dyn Hold>, HoldError> {
            self.asked.fetch_add(1, SeqCst);
            if self.refuses.load(SeqCst) {
                return Err(HoldError::Refused("recusado".into()));
            }
            if self.stuck.load(SeqCst) {
                return Err(HoldError::Failed("não respondeu".into()));
            }
            self.open.fetch_add(1, SeqCst);
            Ok(Box::new(FakeHold { open: self.open.clone(), lost: self.lost.clone() }))
        }

        fn power(&self) -> Power {
            if self.battery.load(SeqCst) { Power::Battery } else { Power::Plugged }
        }
    }

    struct Scene {
        mgr: Manager,
        port: Arc<Fake>,
        run: tokio::task::JoinHandle<()>,
    }

    impl Drop for Scene {
        fn drop(&mut self) {
            self.run.abort();
        }
    }

    const QUICK: Pace = Pace { grace: Duration::from_millis(300), check: Duration::from_millis(60), terminal_quiet: Duration::from_millis(400) };

    impl Scene {
        async fn new(port: Fake) -> Self {
            let mgr = Manager::with_binaries(Store::in_memory().unwrap(), HashMap::from([(AgentKind::Codex, "/nao/existe".into())])).unwrap();
            assert_eq!(mgr.awake().unwrap().state, AwakeState::Unavailable, "desligado, nada é pedido");
            let port = Arc::new(port);
            let run = tokio::spawn(mgr.clone().run_awake(port.clone(), QUICK));
            let scene = Self { mgr, port, run };
            scene.until(AwakeState::Idle).await;
            scene
        }

        /// Uma tarefa num turno, como o `Runner` a deixa.
        fn start(&self) -> Task {
            let task: Task = serde_json::from_value(serde_json::json!({
                "id": Uuid::new_v4(), "agent": "codex", "prompt": "p", "cwd": std::env::temp_dir(), "status": "running",
                "created_at": chrono::Utc::now(), "started_at": null, "finished_at": null, "exit_code": null,
                "session_id": null, "cost_usd": null, "summary": null, "retry_of": null,
            }))
            .unwrap();
            self.mgr.inner.store.save_task(&task).unwrap();
            self.mgr.inner.running.lock().unwrap().insert(task.id, tokio::sync::oneshot::channel().0);
            self.mgr.publish(BusMessage::TaskUpdated(task.clone()));
            task
        }

        fn change(&self, task: &mut Task, status: TaskStatus, waiting: Option<WaitReason>) {
            (task.status, task.waiting) = (status, waiting);
            if status != TaskStatus::Running {
                self.mgr.inner.running.lock().unwrap().remove(&task.id);
            }
            self.mgr.publish(BusMessage::TaskUpdated(task.clone()));
        }

        async fn until(&self, state: AwakeState) {
            let mut now = self.mgr.inner.awake.now.subscribe();
            let reached = now.wait_for(|now| now.state == state && now.applied.is_some());
            assert!(tokio::time::timeout(Duration::from_secs(10), reached).await.is_ok(), "não chegou a {state:?}");
            assert_eq!(self.port.open.load(SeqCst), usize::from(state == AwakeState::Holding), "{state:?}");
        }

        async fn stays(&self, state: AwakeState, millis: u64) {
            tokio::time::sleep(Duration::from_millis(millis)).await;
            assert_eq!(self.mgr.awake().unwrap().state, state);
        }

        fn asked(&self) -> usize {
            self.port.asked.load(SeqCst)
        }
    }

    #[tokio::test]
    async fn um_pedido_so_para_todas_as_tarefas_e_solta_com_a_ultima() {
        let s = Scene::new(Fake::default()).await;
        let (mut a, mut b) = (s.start(), s.start());
        s.until(AwakeState::Holding).await;
        s.change(&mut a, TaskStatus::Completed, None);
        s.stays(AwakeState::Holding, 500).await;
        s.change(&mut b, TaskStatus::Failed, None);
        s.until(AwakeState::Idle).await;
        assert_eq!(s.asked(), 1);
    }

    #[tokio::test]
    async fn esperar_o_usuario_ou_a_fila_solta_e_o_segundo_plano_segura() {
        let s = Scene::new(Fake::default()).await;
        let mut task = s.start();
        s.change(&mut task, TaskStatus::Running, Some(WaitReason::Background));
        s.until(AwakeState::Holding).await;
        s.stays(AwakeState::Holding, 500).await;
        s.change(&mut task, TaskStatus::Running, Some(WaitReason::Permission));
        s.until(AwakeState::Idle).await;
        s.change(&mut task, TaskStatus::Running, None);
        s.until(AwakeState::Holding).await;
        {
            let _waiting = s.mgr.inner.awake.awaiting_user(task.id);
            s.until(AwakeState::Idle).await;
        }
        s.until(AwakeState::Holding).await;
        s.change(&mut task, TaskStatus::Queued, Some(WaitReason::Schedule));
        s.until(AwakeState::Idle).await;
    }

    #[tokio::test]
    async fn turnos_seguidos_nao_soltam_no_meio() {
        let s = Scene::new(Fake::default()).await;
        for _ in 0..4 {
            let mut task = s.start();
            s.until(AwakeState::Holding).await;
            s.change(&mut task, TaskStatus::Completed, None);
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert_eq!(s.asked(), 1);
        s.until(AwakeState::Idle).await;
    }

    #[tokio::test]
    async fn a_copia_antiga_de_uma_tarefa_que_acabou_nao_segura_para_sempre() {
        let s = Scene::new(Fake::default()).await;
        let mut task = s.start();
        let old = task.clone();
        s.until(AwakeState::Holding).await;
        s.change(&mut task, TaskStatus::Completed, None);
        s.mgr.publish(BusMessage::TaskUpdated(old));
        s.until(AwakeState::Idle).await;
    }

    #[tokio::test]
    async fn terminal_aberto_segura_so_enquanto_a_cli_escreve() {
        let s = Scene::new(Fake::default()).await;
        let task = s.start();
        s.until(AwakeState::Holding).await;
        s.mgr.inner.terminal_turns.lock().unwrap().insert(task.id, super::super::terminal::test_mark());
        s.until(AwakeState::Idle).await;
        s.mgr.publish(BusMessage::TaskEvent(crate::TaskEvent {
            task_id: task.id, seq: 1, ts: chrono::Utc::now(), kind: crate::EventKind::Message { text: "oi".into() },
        }));
        s.until(AwakeState::Holding).await;
    }

    #[tokio::test]
    async fn na_bateria_solta_e_volta_na_tomada_ou_com_a_opcao() {
        let s = Scene::new(Fake::default()).await;
        let _task = s.start();
        s.until(AwakeState::Holding).await;
        s.port.battery.store(true, SeqCst);
        s.until(AwakeState::Battery).await;
        s.port.battery.store(false, SeqCst);
        s.until(AwakeState::Holding).await;
        s.port.battery.store(true, SeqCst);
        s.until(AwakeState::Battery).await;
        let set = |enabled, on_battery| s.mgr.set_awake(AwakeSettings { enabled, on_battery });
        assert_eq!(set(true, true).await.unwrap().state, AwakeState::Holding, "a resposta já traz o estado novo");
        assert_eq!(set(false, true).await.unwrap().state, AwakeState::Off);
        s.until(AwakeState::Off).await;
    }

    #[tokio::test]
    async fn recusado_pelo_sistema_nao_insiste_ate_a_escolha_ser_salva() {
        let s = Scene::new(Fake { refuses: true.into(), ..Fake::default() }).await;
        let mut task = s.start();
        s.until(AwakeState::Unavailable).await;
        s.change(&mut task, TaskStatus::Completed, None);
        s.start();
        s.stays(AwakeState::Unavailable, 300).await;
        assert_eq!((s.asked(), s.mgr.awake().unwrap().reason.as_deref()), (1, Some("recusado")));
        s.port.refuses.store(false, SeqCst);
        assert_eq!(s.mgr.set_awake(AwakeSettings::default()).await.unwrap().state, AwakeState::Holding);
    }

    #[tokio::test]
    async fn quem_nao_respondeu_e_tentado_de_novo_no_mesmo_trabalho() {
        let s = Scene::new(Fake { stuck: true.into(), ..Fake::default() }).await;
        let _task = s.start();
        s.until(AwakeState::Unavailable).await;
        assert_eq!(s.mgr.awake().unwrap().reason.as_deref(), Some("não respondeu"));
        s.port.stuck.store(false, SeqCst);
        s.until(AwakeState::Holding).await;
        assert!(s.asked() >= 2 && s.mgr.awake().unwrap().reason.is_none());
    }

    #[tokio::test]
    async fn quem_espera_a_subtarefa_so_segura_por_ela() {
        let s = Scene::new(Fake::default()).await;
        let (parent, mut child) = (s.start(), s.start());
        s.until(AwakeState::Holding).await;
        let waiting = s.mgr.hold_mail(parent.id);
        s.stays(AwakeState::Holding, 500).await;
        s.change(&mut child, TaskStatus::Running, Some(WaitReason::Permission));
        s.until(AwakeState::Idle).await;
        drop(waiting);
        s.until(AwakeState::Holding).await;
    }

    #[tokio::test]
    async fn pedido_que_caiu_e_refeito_e_parar_o_daemon_solta() {
        let s = Scene::new(Fake::default()).await;
        let _task = s.start();
        s.until(AwakeState::Holding).await;
        s.port.lost.store(true, SeqCst);
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert_eq!((s.asked(), s.port.open.load(SeqCst)), (2, 1));
        s.run.abort();
        while !s.run.is_finished() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        assert_eq!(s.port.open.load(SeqCst), 0);
    }

    #[tokio::test]
    async fn mensagens_perdidas_do_barramento_fazem_reler_o_banco() {
        let s = Scene::new(Fake::default()).await;
        let mut task = s.start();
        s.until(AwakeState::Holding).await;
        // Num runtime de uma thread, nada disto é lido antes de o canal (4096) transbordar.
        task.status = TaskStatus::Completed;
        s.mgr.inner.store.save_task(&task).unwrap();
        s.mgr.publish(BusMessage::TaskUpdated(task));
        for _ in 0..5000 {
            s.mgr.publish(BusMessage::PanelsChanged);
        }
        s.until(AwakeState::Idle).await;
    }
}
