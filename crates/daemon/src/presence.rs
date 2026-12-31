//! Quem está olhando o app, e o compasso das vigias que só alimentam a tela (ADR 0107).
//!
//! - **O app diz, o daemon não adivinha.** Cada janela manda `{"kind":"presence","looking":true}` pelo WebSocket enquanto é vista e usada. A
//!   conexão que fecha deixa de contar, e quem nunca disse nada (a CLI, um cliente de fora) não conta.
//! - **Sem ninguém olhando, a vigia lê menos**: `AV_IDLE_WATCH_FACTOR` vezes (`1` não muda nada). Quem volta vê o estado de agora: o que passou
//!   da hora normal é lido na volta.
//! - **O que alguém espera não desacelera**: os gatilhos dos bots, as esperas das conversas e os checks que ainda rodam.

use std::sync::Arc;
use std::time::Duration;

use tokio::sync::watch;
use tokio::time::{Instant, Interval, MissedTickBehavior};

pub(crate) const DEFAULT_FACTOR: u32 = 5;
const MAX_FACTOR: u32 = 60;

/// O valor de `AV_IDLE_WATCH_FACTOR`: de 1 (o mesmo ritmo sempre) a [`MAX_FACTOR`].
pub(crate) fn factor_from(value: Option<&str>) -> u32 {
    value.and_then(|v| v.trim().parse::<u32>().ok()).map_or(DEFAULT_FACTOR, |factor| factor.clamp(1, MAX_FACTOR))
}

/// Quantas janelas estão sendo olhadas agora.
pub(crate) struct Presence {
    viewers: watch::Sender<usize>,
    factor: u32,
}

impl Presence {
    pub fn new(factor: u32) -> Arc<Self> {
        Arc::new(Self { viewers: watch::Sender::new(0), factor: factor.max(1) })
    }

    pub fn viewer(self: &Arc<Self>) -> Viewer {
        Viewer { presence: self.clone(), looking: false }
    }

    fn looking(&self) -> bool {
        *self.viewers.borrow() > 0
    }
}

/// Uma conexão do app. Fechada, deixa de contar.
pub(crate) struct Viewer {
    presence: Arc<Presence>,
    looking: bool,
}

impl Viewer {
    pub fn set(&mut self, looking: bool) {
        if std::mem::replace(&mut self.looking, looking) != looking {
            self.presence.viewers.send_modify(|n| *n = if looking { *n + 1 } else { n.saturating_sub(1) });
        }
    }
}

impl Drop for Viewer {
    fn drop(&mut self) {
        self.set(false);
    }
}

/// O compasso de uma vigia: a hora da próxima volta e o que está na hora de ler nela.
pub(crate) struct Pace {
    presence: Arc<Presence>,
    changes: watch::Receiver<usize>,
    tick: Interval,
    every: Duration,
    looking: bool,
}

impl Pace {
    /// A primeira volta sai na hora.
    pub fn new(presence: Arc<Presence>, secs: u64) -> Self {
        let every = Duration::from_secs(secs);
        let mut tick = tokio::time::interval(every);
        tick.set_missed_tick_behavior(MissedTickBehavior::Delay);
        Self { changes: presence.viewers.subscribe(), looking: presence.looking(), presence, tick, every }
    }

    /// Espera a próxima volta: a hora dela, ou alguém que voltou a olhar.
    pub async fn next(&mut self) {
        loop {
            let ticked = tokio::select! {
                _ = self.tick.tick() => true,
                Ok(()) = self.changes.changed() => false,
            };
            let before = std::mem::replace(&mut self.looking, self.presence.looking());
            if ticked || (self.looking && !before) {
                return;
            }
        }
    }

    /// Está na hora de ler de novo o que se lê a cada `rounds` voltas. `last`: quando foi lido. `steady`: não desacelera sem ninguém olhando.
    pub fn due(&self, last: Option<Instant>, rounds: u32, steady: bool) -> bool {
        let slower = if self.looking || steady { 1 } else { self.presence.factor };
        // Meia volta de folga: o relógio não bate no mesmo milissegundo, e quem volta logo depois de uma leitura não precisa de outra.
        last.is_none_or(|at| at.elapsed() + self.every / 2 >= self.every * rounds * slower)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fator_padrao_minimo_e_maximo() {
        let read = [None, Some("1"), Some("0"), Some(" 12 "), Some("500"), Some("x")].map(factor_from);
        assert_eq!(read, [DEFAULT_FACTOR, 1, 1, 12, MAX_FACTOR, DEFAULT_FACTOR]);
    }

    #[tokio::test]
    async fn a_janela_conta_enquanto_e_olhada_e_deixa_de_contar_ao_fechar() {
        let presence = Presence::new(5);
        let (mut first, mut second) = (presence.viewer(), presence.viewer());
        assert!(!presence.looking(), "conectar não é olhar");
        first.set(true);
        first.set(true);
        second.set(true);
        first.set(false);
        assert!(presence.looking());
        drop(second);
        assert!(!presence.looking(), "duas vezes a mesma coisa não conta duas janelas");
    }

    #[tokio::test]
    async fn sem_ninguem_olhando_a_vigia_le_menos_e_quem_volta_a_acorda() {
        let presence = Presence::new(5);
        let mut pace = Pace::new(presence.clone(), 100);
        pace.next().await;
        let ago = |secs: u64| Some(Instant::now() - Duration::from_secs(secs));
        assert!(pace.due(None, 1, false), "nunca lido");
        assert!(!pace.due(ago(100), 1, false) && pace.due(ago(500), 1, false));
        assert!(pace.due(ago(100), 1, true), "o que alguém espera segue no ritmo");
        // A próxima volta só viria em 100 segundos.
        let mut viewer = presence.viewer();
        viewer.set(true);
        tokio::time::timeout(Duration::from_secs(5), pace.next()).await.expect("quem voltou não acordou a vigia");
        assert!(pace.due(ago(100), 1, false) && !pace.due(ago(20), 1, false));
        assert!(!pace.due(ago(100), 5, false) && pace.due(ago(500), 5, false), "o que muda pouco é lido a cada cinco voltas");
        // Deixar de olhar não pede uma volta, e o ritmo volta a cair. Quem olha outra vez acorda a vigia de novo.
        for _ in 0..2 {
            viewer.set(false);
            assert!(tokio::time::timeout(Duration::from_millis(100), pace.next()).await.is_err());
            assert!(!pace.due(ago(100), 1, false) && pace.due(ago(500), 1, false));
            viewer.set(true);
            tokio::time::timeout(Duration::from_secs(5), pace.next()).await.expect("quem voltou não acordou a vigia");
            assert!(pace.due(ago(100), 1, false));
        }
    }
}
