//! Avisa quem mede que uma ferramenta cortou a própria resposta para caber no contexto do agent.
//!
//! Cada ferramenta corta do seu jeito (o fim de um log, um diff, um campo), e o aviso no texto é para o agent. Procurar esse
//! texto na resposta confundiria um log que o cita com um corte. Então quem corta chama [`note`], e quem mede roda a chamada
//! dentro de [`watch`]. Fora dele, [`note`] não faz nada. Uma parte que vai para outra thread leva a marca com [`carry`].

use std::future::Future;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

tokio::task_local! {
    static CUT: Arc<AtomicBool>;
}

/// Roda `work` e diz se algo foi cortado nele.
pub async fn watch<F: Future>(work: F) -> (F::Output, bool) {
    let cut = Arc::new(AtomicBool::new(false));
    let out = CUT.scope(cut.clone(), work).await;
    (out, cut.load(Ordering::Relaxed))
}

/// Algo saiu cortado.
pub fn note() {
    let _ = CUT.try_with(|cut| cut.store(true, Ordering::Relaxed));
}

/// `work` com a marca de agora, para o pool de threads bloqueantes.
pub fn carry<T>(work: impl FnOnce() -> T) -> impl FnOnce() -> T {
    let cut = CUT.try_with(Arc::clone).ok();
    move || match cut {
        Some(cut) => CUT.sync_scope(cut, work),
        None => work(),
    }
}

/// [`crate::redaction::clip`], avisando se cortou.
pub fn clip(text: &str, max: usize) -> String {
    if text.trim().chars().count() > max {
        note();
    }
    crate::redaction::clip(text, max)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn so_o_corte_de_dentro_conta_tambem_em_outra_thread() {
        note();
        assert_eq!(watch(async { clip("curto", 10) }).await, ("curto".to_owned(), false));
        assert_eq!(watch(async { clip("comprido", 4) }).await, ("com…".to_owned(), true));
        let blocking = watch(async { tokio::task::spawn_blocking(carry(|| clip("comprido", 4))).await.unwrap() });
        assert!(blocking.await.1);
    }
}
