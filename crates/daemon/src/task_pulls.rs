//! A vigia dos pull requests das tarefas (ADR 0038): de tempos em tempos (`AV_TASK_PR_WATCH_SECS`), consulta no
//! provedor o estado e os checks de cada tarefa com PR aberto e a worktree de pé, ou mesclado com o CI ainda rodando
//! (`Manager::refresh_task_pull`). O que mudou chega ao app pelo barramento, como qualquer mudança de tarefa. Na mesma
//! volta, atualiza os PRs e as issues ligados às conversas recentes (`Manager::watch_links`, ADR 0069).
//!
//! Regras:
//! - Só consulta: a vigia nunca publica, nunca manda mensagem ao agent e nunca mexe na worktree.
//! - Uma tarefa por vez, com a falha de uma (sem rede, provedor sem login) só no log de depuração.
//! - Intervalo 0 desliga; o mínimo é [`MIN_WATCH_SECS`], para não bater no limite da API.

use std::time::Duration;

use av_core::Manager;

/// Intervalo padrão da vigia, em segundos.
pub const DEFAULT_WATCH_SECS: u64 = 120;
/// O menor intervalo aceito.
pub const MIN_WATCH_SECS: u64 = 30;

/// O intervalo pedido em `AV_TASK_PR_WATCH_SECS`: 0 desliga, o resto respeita o mínimo.
pub(crate) fn watch_interval_from(value: Option<&str>) -> u64 {
    match value.and_then(|v| v.trim().parse::<u64>().ok()) {
        Some(0) => 0,
        Some(secs) => secs.max(MIN_WATCH_SECS),
        None => DEFAULT_WATCH_SECS,
    }
}

async fn watch_once(manager: &Manager) {
    let listing = manager.clone();
    let tasks = match tokio::task::spawn_blocking(move || listing.tasks_with_moving_pull()).await {
        Ok(Ok(tasks)) => tasks,
        Ok(Err(e)) => return tracing::warn!("vigia dos pull requests: {e}"),
        Err(e) => return tracing::warn!("vigia dos pull requests: {e}"),
    };
    for task in tasks {
        if let Err(e) = manager.refresh_task_pull(task).await {
            tracing::debug!(%task, "pull request da tarefa não consultado: {e}");
        }
    }
    if let Err(e) = manager.watch_links().await {
        tracing::warn!("vigia dos vínculos das conversas: {e}");
    }
}

/// O laço da vigia (nada com o intervalo 0).
pub(crate) fn spawn_watch(manager: Manager, secs: u64) -> Option<tokio::task::JoinHandle<()>> {
    if secs == 0 {
        return None;
    }
    Some(tokio::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_secs(secs));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tick.tick().await;
            av_core::origin::scope(av_core::plugin_usage::UsageOrigin::Watch, watch_once(&manager)).await;
        }
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn intervalo_da_vigia() {
        assert_eq!(watch_interval_from(None), DEFAULT_WATCH_SECS);
        assert_eq!(watch_interval_from(Some("0")), 0);
        assert_eq!(watch_interval_from(Some("5")), MIN_WATCH_SECS);
        assert_eq!(watch_interval_from(Some(" 300 ")), 300);
        assert_eq!(watch_interval_from(Some("x")), DEFAULT_WATCH_SECS);
    }
}
