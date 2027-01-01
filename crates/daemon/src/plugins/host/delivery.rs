//! Uma fila por concessão, independente do processo. Só o consumidor grava
//! o estado SQLite. O mesmo delivery_id acompanha cada tentativa até o aceite.
use super::*;
use crate::plugins::extensions;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use tokio::sync::{broadcast, oneshot};
use uuid::Uuid;

/// Uma expressão de cinco campos, em UTC. São duas agendas quando o dia do mês e o da semana valem um ou outro.
pub(crate) struct Cron(Vec<cron::Schedule>);

impl Cron {
    /// Os disparos depois de `now`, em ordem.
    pub(crate) fn after(&self, now: &DateTime<Utc>) -> impl Iterator<Item = DateTime<Utc>> + '_ {
        let next = |at: &DateTime<Utc>| self.0.iter().filter_map(|s| s.after(at).next()).min();
        std::iter::successors(next(now), move |at| next(at))
    }
}

pub(crate) fn cron(expr: &str) -> Option<Cron> {
    let fields: Vec<&str> = expr.split_whitespace().collect();
    if expr.len() > 128 || fields.len() != 5 {
        return None;
    }
    let [minute, hour, day, month, week] = [fields[0], fields[1], fields[2], fields[3], fields[4]];
    let weekday = unix_weekdays(week)?;
    // Como no cron do Unix: com o dia do mês e o da semana preenchidos (nenhum começa com `*`), basta um deles. A
    // biblioteca `cron` exige os dois.
    let filled = |field: &str| !field.starts_with(['*', '?']);
    let days = if filled(day) && filled(week) { vec![(day, "*"), ("*", weekday.as_str())] } else { vec![(day, weekday.as_str())] };
    let schedules = days
        .into_iter()
        .map(|(day, weekday)| format!("0 {minute} {hour} {day} {month} {weekday}").parse::<cron::Schedule>().ok())
        .collect::<Option<Vec<_>>>()?;
    let cron = Cron(schedules);
    cron.after(&Utc::now()).next()?;
    Some(cron)
}

/// O dia da semana com números do cron do Unix (0 ou 7 = domingo, 1 = segunda...) trocados pelos nomes: a
/// biblioteca `cron` conta de 1 (domingo) a 7, e `1-5` cairia de domingo a quinta.
fn unix_weekdays(field: &str) -> Option<String> {
    const NAMES: [&str; 8] = ["SUN", "MON", "TUE", "WED", "THU", "FRI", "SAT", "SUN"];
    let day = |part: &str| -> Option<String> {
        if part.bytes().all(|b| b.is_ascii_digit()) && !part.is_empty() {
            NAMES.get(part.parse::<usize>().ok()?).map(|n| (*n).to_owned())
        } else {
            Some(part.to_owned())
        }
    };
    let items = field.split(',').map(|item| {
        let (base, step) = match item.split_once('/') {
            Some((base, step)) => (base, Some(step)),
            None => (item, None),
        };
        // Uma faixa numérica vira a lista dos dias: `5-7` seria `FRI-SUN`, que a biblioteca recusa por ir do 6 ao 1.
        let range = base.split_once('-').and_then(|(from, to)| Some((from.parse::<usize>().ok()?, to.parse::<usize>().ok()?)));
        if let Some((from, to)) = range {
            let step = step.map_or(Some(1), |step| step.parse::<usize>().ok().filter(|step| *step > 0))?;
            let days = NAMES.get(from..=to).filter(|days| !days.is_empty())?;
            return Some(days.iter().step_by(step).copied().collect::<Vec<_>>().join(","));
        }
        let base = base.split('-').map(day).collect::<Option<Vec<_>>>()?.join("-");
        Some(match step { Some(step) => format!("{base}/{step}"), None => base })
    });
    Some(items.collect::<Option<Vec<_>>>()?.join(","))
}

#[derive(Default, Clone, Serialize, Deserialize)]
struct Queue {
    generation: Uuid,
    next: Option<DateTime<Utc>>,
    pending: VecDeque<Value>,
    history: VecDeque<Value>,
    dropped: u64,
}

impl Queue {
    fn push(&mut self, mut value: Value) {
        if self.pending.len() >= 512 {
            self.dropped += 1;
            return;
        }
        value["delivery_id"] = json!(Uuid::new_v4());
        self.pending.push_back(value);
    }
    fn tick(&mut self, now: DateTime<Utc>, policy: &extensions::Extensions) -> bool {
        if self.next.is_some_and(|due| due > now) || self.pending.len() >= 512 {
            return false;
        }
        let due = self.next;
        self.next = if let Some(secs) = policy.interval_secs {
            let step = secs as i64;
            let base = due.unwrap_or(now);
            Some(base + chrono::Duration::seconds(((now - base).num_seconds() / step + 1) * step))
        } else if let Some(expr) = &policy.cron {
            cron(expr).and_then(|s| s.after(&now).next())
        } else {
            return false;
        };
        if let Some(at) = due {
            self.push(json!({"at":at}));
        }
        true
    }
    // A falha de um evento não impede a agenda e vice-versa. Dentro de
    // cada categoria a ordem permanece FIFO, inclusive nas repetições.
    fn ready(&self, retry: &[Instant; 2]) -> Option<usize> {
        let now = Instant::now();
        self.pending
            .iter()
            .position(|v| retry[usize::from(v.get("at").is_some())] <= now)
    }

    fn completed(&mut self, index: usize, outcome: &str) {
        let Some(item) = self.pending.get(index) else {
            return;
        };
        if let Some(at) = item.get("at") {
            self.history.push_front(json!({"at":at,"finished":Utc::now(),"delivery_id":item["delivery_id"],"status":outcome}));
            self.history.truncate(50);
        }
        if outcome != "retry" {
            self.pending.remove(index);
        }
    }
}

fn key(id: &str) -> String {
    format!("plugin-queue:{id}")
}

impl Hosts {
    pub(super) fn sync_workers(self: &Arc<Self>, approved: &[ApprovedPlugin]) {
        let mut workers = self.workers.lock().unwrap();
        workers.retain(|id, (g, _)| {
            approved
                .iter()
                .any(|p| p.manifest.id == *id && p.generation == *g)
        });
        for p in approved {
            let live = p.extensions.live_events && p.manifest.contributes.events;
            if !live && p.extensions.interval_secs.is_none() && p.extensions.cron.is_none() {
                continue;
            }
            let id = p.manifest.id.clone();
            if workers.contains_key(&id) {
                continue;
            }
            let (tx, rx) = oneshot::channel();
            workers.insert(id.clone(), (p.generation, tx));
            let worker = Worker {
                owner: Arc::downgrade(self),
                manager: self.manager.clone(),
                id,
                generation: p.generation,
                policy: p.extensions.clone(),
                scopes: p.manifest.permissions.scopes.clone(),
                live,
                bus: self.manager.subscribe(),
                services: self.manager.service_transitions(),
            };
            tokio::spawn(worker.run(rx));
        }
    }

    pub(crate) async fn diagnostics(&self, id: String) -> Result<Value, String> {
        let peer = self
            .hosts
            .lock()
            .unwrap()
            .get(&id)
            .and_then(|h| h.status.borrow().peer.clone());
        let telemetry = self.telemetry.clone();
        let (m, r) = (self.manager.clone(), self.registry.clone());
        tokio::task::spawn_blocking(move || {
            let plugin = r
                .approved_plugin(&m, &id)
                .map_err(|e| e.to_string())?
                .ok_or("plugin sem aprovação")?;
            let mut q = m
                .load_setting::<Queue>(&key(&id))
                .map_err(|e| e.to_string())?;
            if q.generation != plugin.generation {
                q = Queue::default();
            }
            let usage = peer
                .as_ref()
                .and_then(|p| p.pid)
                .and_then(crate::plugins::protocol::usage);
            let mut out = crate::plugins::telemetry::details(&telemetry, &id).map_err(|e| e.to_string())?;
            let rest = json!({"usage":usage,"protocol":peer.map(|p|p.protocol),
                "pending":q.pending.len(),"dropped":q.dropped,"next":q.next,"history":q.history});
            if let (Value::Object(out), Value::Object(rest)) = (&mut out, rest) {
                out.extend(rest);
            }
            Ok(out)
        })
        .await
        .map_err(|e| e.to_string())?
    }
}

struct Worker {
    owner: Weak<Hosts>,
    manager: Manager,
    id: String,
    generation: Uuid,
    policy: extensions::Extensions,
    scopes: Vec<String>,
    live: bool,
    bus: broadcast::Receiver<av_core::BusMessage>,
    services: broadcast::Receiver<av_core::manager::ServiceTransition>,
}

impl Worker {
    fn peer(&self) -> Option<Peer> {
        let owner = self.owner.upgrade()?;
        let host = owner.hosts.lock().unwrap().get(&self.id)?.clone();
        if host.plugin.lock().unwrap().generation != self.generation {
            return None;
        }
        host.status.borrow().peer.clone()
    }
    async fn load(&self) -> Option<Queue> {
        let (m, k) = (self.manager.clone(), key(&self.id));
        let q = tokio::task::spawn_blocking(move || m.load_setting::<Queue>(&k))
            .await
            .ok()?
            .ok()?;
        Some(if q.generation == self.generation {
            q
        } else {
            Queue {
                generation: self.generation,
                ..Default::default()
            }
        })
    }
    async fn save(&self, q: &Queue) -> bool {
        let (owner, id, q) = (self.owner.clone(), self.id.clone(), q.clone());
        tokio::task::spawn_blocking(move || {
            let Some(owner) = owner.upgrade() else {
                return false;
            };
            // O consumidor de uma concessão antiga não pode sobrescrever a fila nova.
            let workers = owner.workers.lock().unwrap();
            if workers.get(&id).is_none_or(|(g, _)| *g != q.generation) {
                return false;
            }
            owner.manager.save_setting(&key(&id), &q).is_ok()
        })
        .await
        .unwrap_or(false)
    }
    async fn event(&self, msg: av_core::BusMessage) -> Option<Value> {
        if !self.policy.restricted() {
            return extensions::event(msg, &self.scopes);
        }
        // Sem copiar a mensagem: ela pode ser a saída inteira de uma ferramenta, e quase nenhuma vira evento.
        use av_core::EventKind as E;
        let (relevant, scope) = match &msg {
            av_core::BusMessage::TaskEvent(e) => (matches!(e.kind, E::Result { .. } | E::PermissionRequest { .. } | E::PermissionDecision { .. }), "tasks:read"),
            av_core::BusMessage::WorkWatchChanged { changes } => (!changes.is_empty(), "work_items:read"),
            _ => return None,
        };
        if !relevant || !self.scopes.iter().any(|s| s == scope) {
            return None;
        }
        let (m, p, scopes) = (
            self.manager.clone(),
            self.policy.clone(),
            self.scopes.clone(),
        );
        tokio::task::spawn_blocking(move || {
            p.filter_event(&m, msg)
                .and_then(|e| extensions::event(e, &scopes))
        })
        .await
        .ok()
        .flatten()
    }

    async fn run(mut self, mut stop: oneshot::Receiver<()>) {
        let mut q = loop {
            if let Some(queue) = self.load().await {
                break queue;
            }
            tokio::select! {_= &mut stop=>return,_=tokio::time::sleep(Duration::from_secs(2))=>{}}
        };
        let mut tick = tokio::time::interval(Duration::from_secs(1));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let mut retry = [Instant::now(); 2];
        let mut index = 0;
        let mut sending: Option<BoxFuture<'static, &'static str>> = None;
        let mut dirty = false;
        loop {
            if dirty {
                if !self.save(&q).await {
                    tracing::warn!("plugins: falha ao persistir fila de {}", self.id);
                    tokio::select! {_= &mut stop=>return,_=tokio::time::sleep(Duration::from_secs(1))=>continue}
                }
                dirty = false;
            }
            if sending.is_none()
                && let Some(next) = q.ready(&retry)
                && let Some(peer) = self.peer()
            {
                index = next;
                sending = Some(Box::pin(send(peer, q.pending[index].clone())));
            }
            use broadcast::error::RecvError;
            tokio::select! {
                _ = &mut stop => return,
                _ = tick.tick() => dirty = q.tick(Utc::now(), &self.policy),
                result = async { sending.as_mut().unwrap().await }, if sending.is_some() => {
                    sending = None;
                    if result == "retry" {
                        let category = usize::from(q.pending[index].get("at").is_some());
                        retry[category] = Instant::now() + Duration::from_secs(5);
                    }
                    q.completed(index, result);
                    dirty = true;
                },
                msg = self.services.recv(), if self.live && self.scopes.iter().any(|s| s == "projects:read") => {
                    match msg {
                        Ok(e) if self.policy.project(Some(&e.project.to_string())).is_ok() => {
                            q.push(json!({"event": {
                                "kind":"service_status", "service_id":e.service,
                                "project_id":e.project, "status":e.status, "exit_code":e.code
                            }}));
                        }
                        Ok(_) => continue,
                        Err(RecvError::Lagged(n)) => q.dropped += n,
                        Err(_) => return,
                    }
                    dirty = true;
                },
                msg = self.bus.recv(), if self.live => {
                    match msg {
                        Ok(msg) => {
                            let Some(value) = self.event(msg).await else {continue};
                            q.push(value);
                        }
                        Err(RecvError::Lagged(n)) => q.dropped += n,
                        Err(_) => return,
                    }
                    dirty = true;
                }
            }
        }
    }
}

async fn send(peer: Peer, item: Value) -> &'static str {
    let (method, cap) = if item.get("at").is_some() {
        ("schedule", "schedule_ack")
    } else {
        ("event", "event_ack")
    };
    if peer.supports(cap) {
        if peer
            .request(method, item, Duration::from_secs(30))
            .await
            .is_ok()
        {
            "ok"
        } else {
            "retry"
        }
    } else if peer.notify(method, item).is_ok() {
        "sent"
    } else {
        "retry"
    }
}

#[test]
fn recupera_intervalo_sem_rajada_e_preserva_identificador() {
    let policy = extensions::Extensions {
        interval_secs: Some(60),
        ..Default::default()
    };
    let mut q = Queue::default();
    let now = Utc::now();
    assert!(q.tick(now, &policy));
    assert!(q.tick(now + chrono::Duration::seconds(190), &policy));
    assert_eq!(q.next, Some(now + chrono::Duration::seconds(240)));
    assert_eq!(q.pending.len(), 1);
    q.completed(0, "retry");
    let mut restored: Queue = serde_json::from_value(json!(q)).unwrap();
    assert_eq!(q.pending, restored.pending);
    restored.completed(0, "ok");
    assert!(restored.pending.is_empty());
    assert_eq!(restored.history.len(), 2);
}
#[test]
fn cron_recusa_intervalo_simultaneo_e_minuto_invalido() {
    assert!(cron("*/15 8-18 * * *").is_some());
    assert!(cron("0 9 * * MON-FRI").is_some());
    assert!(cron("60 * * * *").is_none());
    assert!(
        extensions::Extensions {
            cron: Some("* * * * *".into()),
            interval_secs: Some(60),
            ..Default::default()
        }
        .validate()
        .is_err()
    );
}

#[test]
fn falha_nao_bloqueia_a_outra_categoria() {
    let mut q = Queue::default();
    q.push(json!({"event":{"kind":"services_changed"}}));
    q.push(json!({"at":Utc::now()}));
    let now = Instant::now();
    let retry = [now + Duration::from_secs(5), now];
    assert_eq!(q.ready(&retry), Some(1));
    q.completed(1, "ok");
    assert_eq!(q.ready(&retry), None);
    assert_eq!(q.pending.len(), 1);
}

#[cfg(test)]
mod cron_tests {
    use super::*;
    use chrono::{Datelike, TimeZone, Weekday};

    #[test]
    fn dia_da_semana_segue_o_cron_do_unix() {
        let depois = |expr: &str| cron(expr).unwrap().after(&Utc.with_ymd_and_hms(2026, 12, 13, 12, 0, 0).unwrap()).next().unwrap();
        // 13/12/2026 é domingo: `1-5` começa na segunda, não no domingo.
        assert_eq!(depois("0 9 * * 1-5").weekday(), Weekday::Mon);
        assert_eq!(depois("0 9 * * 0").weekday(), Weekday::Sun);
        assert_eq!(depois("0 9 * * 7").weekday(), Weekday::Sun);
        assert_eq!(depois("0 9 * * MON-FRI").weekday(), Weekday::Mon);
        assert_eq!(depois("0 9 * * 6").weekday(), Weekday::Sat);
        assert!(cron("0 9 * * 8").is_none());
        // Faixas que passam pelo domingo como 7.
        let week = |expr: &str| cron(expr).unwrap().after(&Utc.with_ymd_and_hms(2026, 12, 13, 12, 0, 0).unwrap()).take(7).map(|at| at.weekday()).collect::<Vec<_>>();
        assert_eq!(week("0 9 * * 5-7")[..3], [Weekday::Fri, Weekday::Sat, Weekday::Sun]);
        assert_eq!(week("0 9 * * 1-7")[..7], [Weekday::Mon, Weekday::Tue, Weekday::Wed, Weekday::Thu, Weekday::Fri, Weekday::Sat, Weekday::Sun]);
        assert_eq!(week("0 9 * * 1-5/2")[..3], [Weekday::Mon, Weekday::Wed, Weekday::Fri]);
        for refused in ["0 9 * * 5-1", "0 9 * * 1-8", "0 9 * * 1-5/0"] {
            assert!(cron(refused).is_none(), "{refused}");
        }
    }

    #[test]
    fn dia_do_mes_e_dia_da_semana_somam_como_no_cron_do_unix() {
        // 13/12/2026 é domingo.
        let dias = |expr: &str, n: usize| cron(expr).unwrap().after(&Utc.with_ymd_and_hms(2026, 12, 13, 12, 0, 0).unwrap()).take(n).map(|at| at.day()).collect::<Vec<_>>();
        assert_eq!(dias("0 9 15 * 1", 3), [14, 15, 21], "dia 15 ou segunda");
        // Com `*` (ou `*/n`) num dos dois, os dois precisam bater.
        assert_eq!(dias("0 9 */2 * 1", 2), [21, 11]);
        assert_eq!(dias("0 9 15 * *", 2), [15, 15]);
        assert_eq!(dias("0 9 * * 1", 2), [14, 21]);
        // Um dia que o mês não tem não impede o dia da semana.
        assert_eq!(dias("0 9 31 2 1", 1), [1]);
    }
}
