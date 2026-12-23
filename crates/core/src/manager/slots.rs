//! Vagas das subtarefas (ADR 0023): quantas rodam ao mesmo tempo em cada árvore, ou nas tarefas dos terminais de
//! cada projeto, e a fila das que esperam.
//!
//! - **Tudo é guarda.** O [`Ticket`] entra na fila quando o turno é criado e some com o `Runner`; o [`Pause`]
//!   libera a vaga de quem está dentro de `wait` e some com a chamada. Erro, cancelamento ou queda do cliente
//!   devolvem sozinhos.
//! - **Ordem de chegada.** Só o primeiro da fila abre. Quem espera outra coisa (item, projeto pausado) sai da
//!   frente dos outros com [`Ticket::park`].
//! - **Sem despertar perdido:** quem espera se inscreve antes de conferir ([`Ticket::acquire`]).
//! - **O limite muda com o daemon no ar** (`manager/subtask_limits.rs`): quem espera o relê a cada volta, e quem o muda
//!   grava antes de acordar todos ([`Slots::limit_changed`]). Baixar não tira vaga de ninguém.
//! - Voltar do `wait` não disputa vaga: pode passar do limite por um instante.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};

use tokio::sync::Notify;
use uuid::Uuid;

#[derive(Default)]
pub(super) struct Slots {
    groups: Mutex<Groups>,
    changed: Notify,
}

#[derive(Default)]
struct Groups {
    by_key: HashMap<Uuid, Group>,
    next: u64,
}

#[derive(Default)]
struct Group {
    /// Na ordem de chegada.
    waiting: Vec<Waiting>,
    running: Vec<Running>,
}

struct Waiting {
    number: u64,
    task: Uuid,
    parked: bool,
}

struct Running {
    number: u64,
    task: Uuid,
    /// Chamadas de `wait` abertas: com alguma, não ocupa vaga.
    waits: u32,
}

impl Group {
    fn busy(&self) -> usize {
        self.running.iter().filter(|r| r.waits == 0).count()
    }
}

/// O lugar de um turno na fila e, depois, a vaga dele.
pub(super) struct Ticket {
    slots: Arc<Slots>,
    key: Uuid,
    number: u64,
}

/// Enquanto vive, a vaga da tarefa está livre para as outras.
pub struct Pause {
    slots: Arc<Slots>,
    key: Uuid,
    number: u64,
}

impl Slots {
    fn groups(&self) -> MutexGuard<'_, Groups> {
        self.groups.lock().unwrap_or_else(|p| p.into_inner())
    }

    pub(super) fn enqueue(self: &Arc<Self>, key: Uuid, task: Uuid) -> Ticket {
        let mut groups = self.groups();
        groups.next += 1;
        let number = groups.next;
        groups.by_key.entry(key).or_default().waiting.push(Waiting { number, task, parked: false });
        Ticket { slots: self.clone(), key, number }
    }

    /// A posição da tarefa entre as que não cabem agora; `None` se ela já tem ou vai ter vaga.
    pub(super) fn position(&self, key: Uuid, task: Uuid, limit: usize) -> Option<usize> {
        let groups = self.groups();
        let group = groups.by_key.get(&key)?;
        // As estacionadas (esperando dependência ou projeto pausado) o `try_acquire` pula: não contam na frente.
        let at = group.waiting.iter().filter(|w| !w.parked || w.task == task).position(|w| w.task == task)?;
        let free = limit.saturating_sub(group.busy());
        (at >= free).then(|| at - free + 1)
    }

    /// O limite mudou, e o valor novo já está à vista de quem o lê: todos conferem de novo.
    pub(super) fn limit_changed(&self) {
        self.changed.notify_waiters();
    }

    /// Libera a vaga da tarefa até a guarda sumir. `None` se ela não ocupa nenhuma.
    pub(super) fn pause(self: &Arc<Self>, key: Uuid, task: Uuid) -> Option<Pause> {
        let number = {
            let mut groups = self.groups();
            let running = groups.by_key.get_mut(&key)?.running.iter_mut().find(|r| r.task == task)?;
            running.waits += 1;
            running.number
        };
        self.changed.notify_waiters();
        Some(Pause { slots: self.clone(), key, number })
    }
}

impl Ticket {
    /// Pega a vaga se ela for a próxima e couber.
    pub(super) fn try_acquire(&self, limit: usize) -> bool {
        let mut groups = self.slots.groups();
        let Some(group) = groups.by_key.get_mut(&self.key) else { return false };
        if group.running.iter().any(|r| r.number == self.number) {
            return true;
        }
        let first = group.waiting.iter().position(|w| !w.parked);
        let Some(at) = first.filter(|at| group.waiting[*at].number == self.number) else { return false };
        if group.busy() >= limit {
            return false;
        }
        let entry = group.waiting.remove(at);
        group.running.push(Running { number: entry.number, task: entry.task, waits: 0 });
        drop(groups);
        // Pode haver vaga para a seguinte, que só agora é a primeira.
        self.slots.changed.notify_waiters();
        true
    }

    /// Espera a vaga. `limit` é relido a cada volta.
    pub(super) async fn acquire(&self, limit: impl Fn() -> usize) {
        loop {
            let changed = self.slots.changed.notified();
            tokio::pin!(changed);
            changed.as_mut().enable();
            if self.try_acquire(limit()) {
                return;
            }
            changed.await;
        }
    }

    /// Uma pausa chegou durante a disputa. Devolve a vaga e preserva a ordem de chegada.
    pub(super) fn requeue(&self) {
        let mut groups = self.slots.groups();
        if let Some(group) = groups.by_key.get_mut(&self.key)
            && let Some(at) = group.running.iter().position(|r| r.number == self.number)
        {
            let entry = group.running.remove(at);
            let at = group.waiting.partition_point(|w| w.number < self.number);
            group.waiting.insert(at, Waiting { number: entry.number, task: entry.task, parked: true });
        }
        drop(groups);
        self.slots.changed.notify_waiters();
    }

    /// Espera outra coisa: as de trás podem passar. Volta ao lugar dela com `false`.
    pub(super) fn park(&self, parked: bool) {
        {
            let mut groups = self.slots.groups();
            let group = groups.by_key.get_mut(&self.key);
            if let Some(entry) = group.and_then(|g| g.waiting.iter_mut().find(|w| w.number == self.number)) {
                entry.parked = parked;
            }
        }
        self.slots.changed.notify_waiters();
    }
}

impl Drop for Ticket {
    fn drop(&mut self) {
        {
            let mut groups = self.slots.groups();
            if let Some(group) = groups.by_key.get_mut(&self.key) {
                group.waiting.retain(|w| w.number != self.number);
                group.running.retain(|r| r.number != self.number);
                if group.waiting.is_empty() && group.running.is_empty() {
                    groups.by_key.remove(&self.key);
                }
            }
        }
        self.slots.changed.notify_waiters();
    }
}

impl Drop for Pause {
    fn drop(&mut self) {
        let mut groups = self.slots.groups();
        // O turno pode ter acabado; o seguinte da mesma tarefa tem outro número.
        if let Some(running) = groups.by_key.get_mut(&self.key).and_then(|g| g.running.iter_mut().find(|r| r.number == self.number)) {
            running.waits = running.waits.saturating_sub(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids() -> (Arc<Slots>, Uuid) {
        (Arc::new(Slots::default()), Uuid::new_v4())
    }

    #[test]
    fn abre_na_ordem_de_chegada_e_quem_estaciona_deixa_passar() {
        let (slots, key) = ids();
        let tasks: Vec<Uuid> = (0..4).map(|_| Uuid::new_v4()).collect();
        let tickets: Vec<Ticket> = tasks.iter().map(|t| slots.enqueue(key, *t)).collect();
        assert_eq!(tasks.iter().map(|t| slots.position(key, *t, 2)).collect::<Vec<_>>(), [None, None, Some(1), Some(2)]);
        assert!(!tickets[1].try_acquire(2), "a primeira ainda não abriu");
        tickets[0].park(true);
        assert!(tickets[1].try_acquire(2));
        tickets[0].park(false);
        assert!(!tickets[2].try_acquire(2) && tickets[0].try_acquire(2));
        assert!(!tickets[2].try_acquire(2), "cheio");
        drop(tickets);
        assert!(slots.groups().by_key.is_empty(), "nada fica para trás");
    }

    #[test]
    fn pausa_apos_adquirir_devolve_vaga_e_retoma_na_ordem() {
        let (slots, key) = ids();
        let first = slots.enqueue(key, Uuid::new_v4());
        let second = slots.enqueue(key, Uuid::new_v4());
        let third = slots.enqueue(key, Uuid::new_v4());
        assert!(first.try_acquire(1));
        first.requeue();
        assert!(second.try_acquire(1));
        first.park(false);
        assert!(!first.try_acquire(1));
        drop(second);
        assert!(!third.try_acquire(1));
        assert!(first.try_acquire(1));
    }

    #[test]
    fn posicao_na_fila_nao_conta_as_estacionadas() {
        let (slots, key) = ids();
        let tasks: Vec<Uuid> = (0..3).map(|_| Uuid::new_v4()).collect();
        let tickets: Vec<Ticket> = tasks.iter().map(|t| slots.enqueue(key, *t)).collect();
        assert!(tickets[0].try_acquire(1));
        tickets[1].park(true);
        // A 3ª é a próxima a abrir: a 2ª espera outra coisa.
        assert_eq!(slots.position(key, tasks[2], 1), Some(1));
    }

    #[test]
    fn quem_espera_libera_a_vaga_e_um_turno_novo_nao_herda_a_espera() {
        let (slots, key) = ids();
        let (a, b) = (Uuid::new_v4(), Uuid::new_v4());
        let first = slots.enqueue(key, a);
        let second = slots.enqueue(key, b);
        assert!(first.try_acquire(1) && !second.try_acquire(1));
        let (one, two) = (slots.pause(key, a).unwrap(), slots.pause(key, a).unwrap());
        drop(one);
        assert!(second.try_acquire(1), "a outra chamada ainda espera");
        drop(two);
        assert_eq!(slots.groups().by_key[&key].busy(), 2, "voltar não disputa vaga");
        let old = slots.pause(key, a).unwrap();
        drop(first);
        let again = slots.enqueue(key, a);
        drop(second);
        assert!(again.try_acquire(1));
        let _pause = slots.pause(key, a).unwrap();
        drop(old);
        assert_eq!(slots.groups().by_key[&key].busy(), 0, "a espera do turno velho não mexe na do novo");
        assert!(slots.pause(key, Uuid::new_v4()).is_none());
    }
}
