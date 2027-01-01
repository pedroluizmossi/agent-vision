//! Conta a quem mostra a conversa que um comando dela andou, e fecha os terminais escondidos que ninguém usa mais.
//!
//! - O aviso leva só o id da conversa (`BusMessage::TaskCommands`): a saída pode ter qualquer coisa, e fica na rota do token mestre.
//! - **O primeiro sai na hora** e os seguintes esperam [`EVERY`]: um comando que escreve sem parar não enche o barramento.

use std::time::Duration;

use av_core::Manager;

use super::{HIDDEN_IDLE, Terminals};

const EVERY: Duration = Duration::from_millis(80);
/// De quanto em quanto tempo procura terminais esquecidos.
const SWEEP: Duration = Duration::from_secs(60);

/// O laço dos avisos, até o runtime acabar.
pub(crate) fn spawn(manager: Manager, terminals: Terminals) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut sweep = tokio::time::interval(SWEEP);
        loop {
            tokio::select! {
                () = terminals.reports.signals.changed.notified() => {
                    for task in terminals.reports.take_changed() {
                        manager.notify_task_commands(task);
                    }
                    tokio::time::sleep(EVERY).await;
                }
                _ = sweep.tick() => {
                    let terminals = terminals.clone();
                    if let Err(e) = tokio::task::spawn_blocking(move || terminals.close_forgotten(HIDDEN_IDLE)).await {
                        tracing::error!("terminais esquecidos: {e}");
                    }
                }
            }
        }
    })
}
