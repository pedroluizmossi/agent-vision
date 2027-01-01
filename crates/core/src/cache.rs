//! Cache com validade para consultas caras (catálogo de modelos, estado do git).
//!
//! Cada chave tem um lock assíncrono próprio: chamadas simultâneas para a mesma chave esperam a
//! primeira terminar e reaproveitam o resultado, em vez de repetir o trabalho. Erros retornados
//! pelo carregamento não ficam guardados.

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
        self.get_or_load(key, |at, _| !refresh && at.elapsed() < self.ttl, load).await
    }

    /// Compartilha qualquer valor carregado depois do início do pedido.
    /// Para valores anteriores, reaproveita só os elegíveis ao TTL em consultas sem refresh.
    pub(crate) async fn get_coalescing<E, F, Fut>(
        &self,
        key: K,
        refresh: bool,
        eligible_for_ttl: impl FnOnce(&V) -> bool,
        load: F,
    ) -> Result<V, E>
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = Result<V, E>>,
    {
        let requested_at = Instant::now();
        self.get_or_load(
            key,
            |at, value| at > requested_at || (!refresh && at.elapsed() < self.ttl && eligible_for_ttl(value)),
            load,
        ).await
    }

    async fn get_or_load<E, F, Fut>(
        &self,
        key: K,
        usable: impl FnOnce(Instant, &V) -> bool,
        load: F,
    ) -> Result<V, E>
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = Result<V, E>>,
    {
        let slot = self.slot(&key);
        let mut entry = slot.lock().await;
        if let Some((at, value)) = entry.as_ref()
            && usable(*at, value)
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

    /// Carregamentos antigos podem terminar, mas suas entradas não voltam ao cache.
    pub(crate) fn clear(&self) {
        self.slots.lock().unwrap().clear();
    }

    /// Fica só com as chaves em que `keep` diz sim (as outras são descartadas, como em [`Self::clear`]).
    pub(crate) fn retain(&self, mut keep: impl FnMut(&K) -> bool) {
        self.slots.lock().unwrap().retain(|key, _| keep(key));
    }
}

/// Uma conferência cara e sem chave, que vários pedem ao mesmo tempo: quem chega com uma em andamento espera e leva o
/// resultado dela. [`Self::last`] lê o último sem esperar, mesmo com outra no meio.
pub struct LastCheck<T> {
    turn: tokio::sync::Mutex<()>,
    last: Mutex<Option<(Instant, T)>>,
}

impl<T> Default for LastCheck<T> {
    fn default() -> Self {
        Self { turn: tokio::sync::Mutex::default(), last: Mutex::default() }
    }
}

impl<T: Clone> LastCheck<T> {
    pub async fn run<Fut: Future<Output = T>>(&self, check: impl FnOnce() -> Fut) -> T {
        let asked = Instant::now();
        let _turn = self.turn.lock().await;
        let shared = self.last.lock().unwrap().as_ref().filter(|(at, _)| *at > asked).map(|(_, value)| value.clone());
        if let Some(value) = shared {
            return value;
        }
        let value = check().await;
        *self.last.lock().unwrap() = Some((Instant::now(), value.clone()));
        value
    }

    pub fn last(&self) -> Option<T> {
        self.last.lock().unwrap().as_ref().map(|(_, value)| value.clone())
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

    #[tokio::test]
    async fn compartilha_valor_inelegivel_so_com_pedidos_simultaneos() {
        let cache = TtlCache::<(), bool>::new(Duration::from_secs(60));
        let eligible = |value: &bool| *value;
        let first = cache.get_coalescing((), false, eligible, || async {
            tokio::task::yield_now().await;
            Ok::<_, ()>(false)
        });
        let load = || async { Ok::<_, ()>(true) };
        let concurrent = cache.get_coalescing((), false, eligible, load);
        assert_eq!(tokio::join!(first, concurrent), (Ok(false), Ok(false)));
        assert_eq!(cache.get_coalescing((), false, eligible, load).await, Ok(true));
    }

    #[tokio::test]
    async fn quem_pede_junto_divide_a_conferencia_e_a_anterior_continua_a_vista() {
        let check = LastCheck::<usize>::default();
        let calls = AtomicUsize::new(0);
        let slow = || async {
            tokio::time::sleep(Duration::from_millis(20)).await;
            calls.fetch_add(1, Ordering::SeqCst) + 1
        };
        assert_eq!(check.last(), None);
        assert_eq!(tokio::join!(check.run(slow), check.run(slow)), (1, 1));
        // Pedida depois, é outra; e no meio dela o último valor não some.
        let seen = async {
            tokio::time::sleep(Duration::from_millis(5)).await;
            check.last()
        };
        assert_eq!(tokio::join!(check.run(slow), seen), (2, Some(1)));
        assert_eq!(check.last(), Some(2));
    }

    #[tokio::test]
    async fn limpar_durante_carregamento_nao_recoloca_o_valor_antigo() {
        let cache = TtlCache::<(), usize>::new(Duration::from_secs(60));
        let (started, wait_started) = tokio::sync::oneshot::channel();
        let (release, wait_release) = tokio::sync::oneshot::channel();
        let old = cache.get_coalescing((), false, |_| true, || async {
            started.send(()).unwrap();
            wait_release.await.unwrap();
            Ok::<_, ()>(1)
        });
        let new = async {
            wait_started.await.unwrap();
            cache.clear();
            let value = cache.get_coalescing((), false, |_| true, || async { Ok::<_, ()>(2) }).await;
            release.send(()).unwrap();
            value
        };
        let values = tokio::time::timeout(Duration::from_secs(2), async { tokio::join!(old, new) })
            .await
            .unwrap();
        assert_eq!(values, (Ok(1), Ok(2)));
        assert_eq!(cache.peek(&()), Some(2));
    }
}
