//! O envio automático do resultado dos comandos da conversa (ADR 0068, atualização de 2026-12-29): quando o comando acaba, o
//! agent recebe o resultado sem o usuário mandar outra mensagem.
//!
//! - **Uma tentativa.** Se a conversa não pode receber agora ([`receives`]), o resultado fica no campo e vai com a próxima
//!   mensagem, como sem o envio automático.
//! - Com um turno em andamento, vale o que vale para uma mensagem do usuário: entra nele ou espera na fila.
//! - O que espera, o que se junta e o que não vai sozinho são de [`super::report`].

use std::time::Instant;

use av_core::{Manager, MessageOptions, MessageOrigin, Task, TaskStatus};

use super::report::{Next, Reports};

/// A conversa pode receber um turno que o usuário não pediu agora. Depois de cancelar ou de uma falha, é ele quem retoma. Com uma
/// pergunta aberta, o resultado vai com a resposta: um turno sem ela deixaria o agent seguir sem a decisão.
pub(crate) fn receives(task: &Task) -> bool {
    !task.asking && task.closed_at.is_none() && !matches!(task.status, TaskStatus::Cancelled | TaskStatus::Failed)
}

fn deliver(manager: &Manager, reports: &Reports, task: uuid::Uuid, enter_turn: bool) {
    let sent = match manager.get_task(task) {
        Ok(found) if receives(&found) => {
            // Uma mensagem do usuário acabou de levar.
            let Some(taken) = reports.take_auto(task) else { return };
            // Quem rodou o comando e escolheu mandá-lo sozinho foi o usuário.
            let options = MessageOptions { enter_turn, parts: vec![taken.part()], origin: Some(MessageOrigin::User), ..Default::default() };
            manager.queue_message_opts(task, String::new(), options).map(|after| taken.sent(&after.queue)).map_err(|e| e.to_string())
        }
        Ok(_) => Err("a conversa espera o usuário".into()),
        Err(e) => Err(e.to_string()),
    };
    if let Err(why) = sent {
        tracing::debug!(%task, "o resultado do comando espera a próxima mensagem: {why}");
        reports.hold(task);
    }
}

/// O laço do envio, até o runtime acabar.
pub(crate) fn spawn(manager: Manager, reports: Reports) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        loop {
            match reports.next(Instant::now()) {
                Next::Idle => reports.signals.ended.notified().await,
                Next::Wait(left) => {
                    let _ = tokio::time::timeout(left, reports.signals.ended.notified()).await;
                }
                Next::Send { task, enter_turn } => {
                    let (manager, reports) = (manager.clone(), reports.clone());
                    if let Err(e) = tokio::task::spawn_blocking(move || deliver(&manager, &reports, task, enter_turn)).await {
                        tracing::error!("envio do resultado de um comando: {e}");
                    }
                }
            }
        }
    })
}
