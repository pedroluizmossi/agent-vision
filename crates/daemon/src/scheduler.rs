//! O relógio dos agendamentos (ADR 0034). As regras (o que dispara, `catch_up`, `skip_if_running`, alvo apagado)
//! ficam no core (`av_core::schedules` e `manager/schedules.rs`); aqui só se acorda na hora.
//!
//! - **Acorda a cada [`TICK`]** e dispara, pelo `Manager::fire_schedule`, os agendamentos ligados com a hora
//!   marcada vencida, um de cada vez, fora do runtime (`blocking`). A hora é a do computador (`chrono::Local`).
//! - **Na subida**, antes da primeira volta, `Manager::resume_schedules`: o que venceu com o daemon desligado roda
//!   uma vez só com `catch_up`; sem ele, só ganha a próxima data.
//! - **Trabalho contínuo** (ADR 0045): a mesma volta chama `Manager::continuous_tick`, que abre as execuções que a
//!   política de cada projeto autoriza. Com o relógio desligado, ele também não roda.
//! - `AV_SCHEDULES=0` desliga o relógio (os agendamentos continuam cadastrados, e o "Rodar agora" vale).
//! - Não avisa pelo barramento: a tarefa aberta já sai como `task_created`, e o app relê a lista dos agendamentos
//!   de tempos em tempos.

use std::time::Duration;

use av_core::Manager;
use chrono::Utc;

use crate::routes::blocking;

/// Intervalo entre as voltas: a execução sai até 15 s depois da hora marcada.
pub(crate) const TICK: Duration = Duration::from_secs(15);

/// `AV_SCHEDULES`: `0`, `false`, `off` ou `no` desligam; qualquer outro valor (ou nada) liga.
pub(crate) fn enabled_from(value: Option<&str>) -> bool {
    !matches!(value.map(|v| v.trim().to_ascii_lowercase()).as_deref(), Some("0" | "false" | "off" | "no"))
}

/// Uma volta: dispara o que venceu. Devolve quantas execuções abriu.
pub(crate) async fn tick_once(manager: &Manager) -> usize {
    let now = Utc::now();
    let due = match blocking(manager, move |m| m.due_schedules(now)).await {
        Ok(due) => due,
        Err(e) => {
            tracing::warn!("não deu para ler os agendamentos: {e}");
            return 0;
        }
    };
    let mut opened = 0;
    for schedule in due {
        let id = schedule.id;
        match blocking(manager, move |m| m.fire_schedule(id, now)).await {
            Ok(Some(execution)) => {
                tracing::info!(schedule = %id, execution = %execution.id(), "agendamento {} abriu a execução", schedule.name);
                opened += 1;
            }
            Ok(None) => {}
            Err(e) => tracing::warn!(schedule = %id, "não deu para disparar o agendamento: {e}"),
        }
    }
    let local = chrono::Local::now().naive_local();
    match tokio::task::spawn_blocking({
        let manager = manager.clone();
        move || manager.continuous_tick(local)
    }).await {
        Ok(n) => opened += n,
        Err(e) => tracing::warn!("a volta do trabalho contínuo caiu: {e}"),
    }
    opened
}

/// Sobe o relógio (`None` quando desligado).
pub(crate) fn spawn(manager: Manager, enabled: bool) -> Option<tokio::task::JoinHandle<()>> {
    if !enabled {
        return None;
    }
    Some(tokio::spawn(async move {
        let now = Utc::now();
        match blocking(&manager, move |m| m.resume_schedules(now)).await {
            Ok(0) => {}
            Ok(n) => tracing::info!("{n} agendamento(s) perdido(s) com o daemon desligado ganharam a próxima data"),
            Err(e) => tracing::warn!("não deu para revisar os agendamentos na subida: {e}"),
        }
        let mut tick = tokio::time::interval(TICK);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tick.tick().await;
            tick_once(&manager).await;
        }
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn av_schedules_so_desliga_com_zero_ou_falso() {
        assert!(enabled_from(None));
        assert!(enabled_from(Some("1")));
        assert!(enabled_from(Some("")));
        for off in ["0", " false ", "OFF", "no"] {
            assert!(!enabled_from(Some(off)), "{off}");
        }
    }
}
