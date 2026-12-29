//! Quem causou o que está rodando agora, para o uso dos plugins (ADR 0080).
//!
//! A origem acompanha a task do tokio ([`scope`]): a entrada do daemon a define (o roteador, uma vigia, um passo de
//! workflow), e quem mede só lê ([`current`]). **`tokio::spawn` e `JoinSet::spawn` não a herdam:** um pedido a um provedor que
//! continua em outra task leva a origem com [`carry`], ou aparece como do próprio daemon. É só para contar: nenhuma permissão
//! depende dela.

use std::future::Future;

use crate::plugin_usage::UsageOrigin;

tokio::task_local! {
    static ORIGIN: UsageOrigin;
}

pub fn current() -> UsageOrigin {
    ORIGIN.try_with(|o| *o).unwrap_or(UsageOrigin::System)
}

pub fn scope<F: Future>(origin: UsageOrigin, work: F) -> impl Future<Output = F::Output> {
    ORIGIN.scope(origin, work)
}

/// Como [`scope`], para um trecho que não espera nada.
pub fn sync_scope<T>(origin: UsageOrigin, work: impl FnOnce() -> T) -> T {
    ORIGIN.sync_scope(origin, work)
}

/// `work` com a origem de agora, para um `spawn`.
pub fn carry<F: Future>(work: F) -> impl Future<Output = F::Output> {
    scope(current(), work)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_origem_so_segue_para_outra_task_com_carry() {
        assert_eq!(current(), UsageOrigin::System);
        scope(UsageOrigin::Sync, async {
            assert_eq!(current(), UsageOrigin::Sync);
            assert_eq!(tokio::spawn(async { current() }).await.unwrap(), UsageOrigin::System);
            assert_eq!(tokio::spawn(carry(async { current() })).await.unwrap(), UsageOrigin::Sync);
        })
        .await;
    }
}
