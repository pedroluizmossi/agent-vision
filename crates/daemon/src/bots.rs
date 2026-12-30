//! Vigia de gatilhos de PR e de falhas de tarefas dos bots.

use std::time::Duration;

use av_core::bots::events::{FailedTracker, TriggerFire};
use av_core::{BusMessage, Manager, Task, TaskFilter, TaskStatus};
use av_core::bots::Bot;

use crate::routes::blocking;
pub(crate) const DEFAULT_WATCH_SECS: u64 = 300;
/// Menos que isso pesa na cota do provedor (cada pedido é uma consulta) sem ganho para quem olha.
pub(crate) const MIN_WATCH_SECS: u64 = 60;

/// O intervalo de `AV_BOT_PR_WATCH_SECS`: 0 desliga, abaixo do mínimo sobe para ele.
pub(crate) fn watch_interval_from(value: Option<&str>) -> u64 {
    match value.and_then(|v| v.trim().parse::<u64>().ok()) {
        Some(0) => 0,
        Some(secs) => secs.max(MIN_WATCH_SECS),
        None => DEFAULT_WATCH_SECS,
    }
}

async fn watch_triggers(manager: &Manager, bots: &[Bot]) {
    for bot in bots {
        let fires = match manager.bot_watch_pulls(bot.id).await {
            Ok(fires) => fires,
            Err(e) => {
                tracing::warn!(bot = %bot.id, "gatilhos de PR: {e}");
                continue;
            }
        };
        for fire in fires {
            match fire.outcome {
                Ok(opened) => tracing::info!(bot = %bot.id, execution = %opened.id(), "gatilho {:?} de {}", fire.event, fire.pull.label()),
                Err(e) => tracing::warn!(bot = %bot.id, "gatilho {:?} de {}: {e}", fire.event, fire.pull.label()),
            }
        }
    }
}

async fn watch_once(manager: &Manager) {
    let bots = match blocking(manager, |m| m.bots()).await {
        Ok(bots) => bots,
        Err(e) => return tracing::warn!("vigia dos bots: não deu para ler os bots: {e}"),
    };
    watch_triggers(manager, &bots).await;
}

const ACTIVE_SEED: usize = 5000;

/// O que os gatilhos `task_failed` e `work_item_added` abriram, no log.
pub(crate) fn log_fires(fires: &[TriggerFire]) {
    for fire in fires {
        match &fire.outcome {
            Ok(opened) => tracing::info!(bot = %fire.bot, execution = %opened.id(), "gatilho {:?} de {}", fire.event, fire.subject),
            Err(e) => tracing::warn!(bot = %fire.bot, "gatilho {:?} de {}: {e}", fire.event, fire.subject),
        }
    }
}

/// Abre as execuções dos bots que esperam a falha de `task`, fora do laço: abri-las não segura o barramento.
fn fire_failed(manager: &Manager, task: Task) {
    let runner = manager.clone();
    tokio::spawn(async move {
        match blocking(&runner, move |m| m.bot_task_failed(&task)).await {
            Ok(fires) => log_fires(&fires),
            Err(e) => tracing::warn!("gatilhos de tarefa que falhou: {e}"),
        }
    });
}

/// O barramento perdeu mensagens: relê as tarefas e devolve as que o `tracker` via em andamento e já falharam. Sem isto, o
/// gatilho sairia só na próxima mudança da tarefa, dias depois.
async fn failed_meanwhile(manager: &Manager, tracker: &mut FailedTracker) -> Vec<Task> {
    let read = blocking(manager, |m| {
        let failed = TaskFilter { status: Some(TaskStatus::Failed), ..TaskFilter::default() };
        let active = TaskFilter { active: true, ..TaskFilter::default() };
        Ok((m.list_tasks(1000, None, &failed)?, m.list_tasks(ACTIVE_SEED, None, &active)?))
    });
    match read.await {
        Ok((failed, active)) => {
            tracker.seed(active.into_iter().map(|t| t.id));
            failed.into_iter().filter(|task| tracker.observe(task)).collect()
        }
        Err(e) => {
            tracing::warn!("gatilhos de tarefa que falhou: não deu para reler as tarefas: {e}");
            Vec::new()
        }
    }
}

/// Segue o barramento e dispara os gatilhos `task_failed` na passagem de uma tarefa em andamento para `failed`.
pub(crate) fn spawn_task_failures(manager: Manager) -> tokio::task::JoinHandle<()> {
    // Assina já, antes de ler as ativas: nada que mude entre as duas coisas (ou antes de a task começar) fica de fora.
    let mut bus = manager.subscribe();
    tokio::spawn(async move {
        use tokio::sync::broadcast::error::RecvError;
        let mut tracker = FailedTracker::default();
        let filter = TaskFilter { active: true, ..TaskFilter::default() };
        match blocking(&manager, move |m| m.list_tasks(ACTIVE_SEED, None, &filter)).await {
            Ok(tasks) => tracker.seed(tasks.into_iter().map(|t| t.id)),
            Err(e) => tracing::warn!("gatilhos de tarefa que falhou: não deu para ler as tarefas ativas: {e}"),
        }
        loop {
            match bus.recv().await {
                Ok(BusMessage::TaskUpdated(task)) => {
                    if tracker.observe(&task) {
                        fire_failed(&manager, task);
                    }
                }
                Ok(BusMessage::TaskDeleted(id)) => tracker.forget(id),
                Ok(_) => {}
                Err(RecvError::Lagged(missed)) => {
                    manager.note_bus_lag(missed);
                    for task in failed_meanwhile(&manager, &mut tracker).await {
                        fire_failed(&manager, task);
                    }
                }
                Err(RecvError::Closed) => break,
            }
        }
    })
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
            av_core::origin::scope(av_core::plugin_usage::UsageOrigin::Bot, watch_once(&manager)).await;
        }
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test(flavor = "multi_thread")]
    async fn tarefa_que_falha_abre_a_execucao_do_bot_uma_vez_e_a_execucao_que_falha_nao_abre_outra() {
        use av_core::bots::{BotInput, BotTriggerInput, TriggerAction, TriggerEvent};
        let dir = tempfile::tempdir().unwrap();
        let project = av_core::paths::canonicalize(dir.path()).unwrap();
        // Toda tarefa falha, também a execução do bot: ela não pode abrir outra (seria um laço).
        let bin = av_fake_cli::sh(
            &dir.path().join("claude"),
            "cat > /dev/null\necho '{\"type\":\"result\",\"subtype\":\"error_during_execution\",\"is_error\":true,\"result\":\"boom\"}'\nexit 1",
        );
        let manager = Manager::with_binaries(av_core::Store::in_memory().unwrap(), [(av_core::AgentKind::ClaudeCode, bin)].into()).unwrap();
        let project = manager.add_project(project.to_str().unwrap(), Some("loja".into())).unwrap();
        let trigger = BotTriggerInput { id: None, event: TriggerEvent::TaskFailed, enabled: None, action: TriggerAction::Run, prompt: "Investigue".into(), source: None, workflow: None };
        let bot = manager
            .save_bot(None, BotInput { name: "Investigador".into(), home_project: Some(project.id), triggers: vec![trigger], ..BotInput::default() })
            .unwrap();
        let follower = spawn_task_failures(manager.clone());
        let spec: av_core::TaskSpec = serde_json::from_value(serde_json::json!({
            "agent": "claude_code", "prompt": "oi", "cwd": project.path, "autonomy": "full", "isolated": false
        }))
        .unwrap();
        let mut bus = manager.subscribe();
        let task = manager.submit(spec).unwrap();
        let run = tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                if let Some(run) = manager.bot_runs(bot.id, 10).unwrap().into_iter().next() {
                    return run;
                }
                let _ = bus.recv().await;
            }
        })
        .await
        .expect("a falha não abriu a execução do bot");
        assert_eq!(manager.get_task(task.id).unwrap().status, av_core::TaskStatus::Failed);
        assert_eq!(run.meta.get("bot.task"), Some(&task.id.to_string()));
        tokio::time::timeout(Duration::from_secs(10), async {
            while !manager.get_task(run.id).unwrap().status.is_settled() {
                let _ = bus.recv().await;
            }
        })
        .await
        .expect("a execução não terminou");
        assert_eq!(manager.get_task(run.id).unwrap().status, av_core::TaskStatus::Failed);
        // Mexer na tarefa que já falhou (fixar) não dispara de novo, e a execução que falhou não abriu outra.
        manager.annotate(task.id, Some(true), None, None).unwrap();
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert_eq!(manager.bot_runs(bot.id, 10).unwrap().len(), 1);
        follower.abort();
    }

    #[tokio::test]
    async fn falha_que_o_barramento_perdeu_e_achada_uma_vez() {
        let dir = tempfile::tempdir().unwrap();
        let bin = av_fake_cli::sh(
            &dir.path().join("claude"),
            "cat > /dev/null\necho '{\"type\":\"result\",\"subtype\":\"error_during_execution\",\"is_error\":true,\"result\":\"boom\"}'\nexit 1",
        );
        let manager = Manager::with_binaries(av_core::Store::in_memory().unwrap(), [(av_core::AgentKind::ClaudeCode, bin)].into()).unwrap();
        let spec: av_core::TaskSpec =
            serde_json::from_value(serde_json::json!({ "agent": "claude_code", "prompt": "oi", "cwd": dir.path(), "autonomy": "full" })).unwrap();
        let task = manager.submit(spec).unwrap();
        for _ in 0..500 {
            if manager.get_task(task.id).unwrap().status.is_settled() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        let mut tracker = FailedTracker::default();
        assert!(failed_meanwhile(&manager, &mut tracker).await.is_empty(), "a falha é de antes da vigia");
        tracker.seed([task.id]);
        let found = failed_meanwhile(&manager, &mut tracker).await;
        assert_eq!(found.iter().map(|t| t.id).collect::<Vec<_>>(), [task.id]);
        assert!(failed_meanwhile(&manager, &mut tracker).await.is_empty());
    }

    #[test]
    fn intervalo_da_vigia_padrao_minimo_e_desligado() {
        assert_eq!(watch_interval_from(None), DEFAULT_WATCH_SECS);
        assert_eq!(watch_interval_from(Some("0")), 0);
        assert_eq!(watch_interval_from(Some("10")), MIN_WATCH_SECS);
        assert_eq!(watch_interval_from(Some(" 900 ")), 900);
        assert_eq!(watch_interval_from(Some("x")), DEFAULT_WATCH_SECS);
    }
}
