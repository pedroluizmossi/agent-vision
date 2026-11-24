//! Cache com validade para consultas caras (catálogo de modelos, estado do git).
//!
//! Cada chave tem um lock assíncrono próprio: chamadas simultâneas para a mesma chave esperam a
//! primeira terminar e reaproveitam o resultado, em vez de repetir o trabalho. Erros não ficam
//! guardados.

use std::collections::HashMap;
use std::future::Future;
use std::hash::Hash;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

type Slot<V> = Arc<tokio::sync::Mutex<Option<(Instant, V)>>>;

pub(crate) struct TtlCache<K, V> {
    ttl: Duration,
    slots: Mutex<HashMap<K, Slot<V>>>,
}

impl<K: Eq + Hash + Clone, V: Clone> TtlCache<K, V> {
    pub(crate) fn new(ttl: Duration) -> Self {
        Self { ttl, slots: Mutex::new(HashMap::new()) }
    }

    fn slot(&self, key: &K) -> Slot<V> {
        self.slots.lock().unwrap().entry(key.clone()).or_default().clone()
    }

    /// Valor ainda válido da chave ou o resultado de `load`. `refresh` ignora o que está guardado.
    pub(crate) async fn get<E, F, Fut>(&self, key: K, refresh: bool, load: F) -> Result<V, E>
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = Result<V, E>>,
    {
        let slot = self.slot(&key);
        let mut entry = slot.lock().await;
        if !refresh
            && let Some((at, value)) = entry.as_ref()
            && at.elapsed() < self.ttl
        {
            return Ok(value.clone());
        }
        let value = load().await?;
        *entry = Some((Instant::now(), value.clone()));
        Ok(value)
    }

    /// O que estiver guardado, mesmo vencido, sem carregar nada nem esperar quem está carregando.
    pub(crate) fn peek(&self, key: &K) -> Option<V> {
        let slot = self.slots.lock().unwrap().get(key).cloned()?;
        let entry = slot.try_lock().ok()?;
        entry.as_ref().map(|(_, value)| value.clone())
    }

    pub(crate) fn clear(&self) {
        self.slots.lock().unwrap().clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[tokio::test]
    async fn reaproveita_dentro_da_validade_e_nao_guarda_erro() {
        let cache = TtlCache::<u8, usize>::new(Duration::from_secs(60));
        let calls = AtomicUsize::new(0);
        let load = || async { Ok::<_, ()>(calls.fetch_add(1, Ordering::SeqCst) + 1) };
        assert_eq!(cache.get(1, false, load).await, Ok(1));
        assert_eq!(cache.get(1, false, load).await, Ok(1));
        assert_eq!(cache.get(1, true, load).await, Ok(2));
        assert_eq!(cache.peek(&1), Some(2));
        assert_eq!(cache.get(2, false, || async { Err::<usize, _>("falhou") }).await, Err("falhou"));
        assert_eq!(cache.peek(&2), None);
        cache.clear();
        assert_eq!(cache.peek(&1), None);
    }

    #[tokio::test]
    async fn chamadas_simultaneas_carregam_uma_vez() {
        let cache = Arc::new(TtlCache::<u8, usize>::new(Duration::from_secs(60)));
        let calls = Arc::new(AtomicUsize::new(0));
        let tasks: Vec<_> = (0..5)
            .map(|_| {
                let (cache, calls) = (cache.clone(), calls.clone());
                tokio::spawn(async move {
                    cache
                        .get(1, false, || async {
                            tokio::time::sleep(Duration::from_millis(20)).await;
                            Ok::<_, ()>(calls.fetch_add(1, Ordering::SeqCst))
                        })
                        .await
                })
            })
            .collect();
        for task in tasks {
            assert_eq!(task.await.unwrap(), Ok(0));
        }
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }
}
