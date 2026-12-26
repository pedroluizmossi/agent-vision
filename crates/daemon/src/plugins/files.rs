//! Conteúdos trocados por referência entre o daemon e um plugin: os arquivos de um pull request e as imagens de um item.
//!
//! Uma mensagem do protocolo tem 1 MiB, e o plugin não precisa ver o que só passa por ele. Tudo fica em memória, é só do
//! plugin a que foi entregue, e some quando a operação acaba ou depois de [`TTL`].

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const TTL: Duration = Duration::from_secs(600);
/// Soma dos conteúdos de um plugin. O maior pull request tem 16 MB.
const MAX_BYTES: usize = 64 * 1024 * 1024;

struct Stored {
    plugin: String,
    at: Instant,
    bytes: Arc<Vec<u8>>,
}

#[derive(Default)]
pub(crate) struct Files(Mutex<HashMap<String, Stored>>);

impl Files {
    /// Guarda e devolve o id. Passando do teto do plugin, os mais antigos dele saem.
    pub(crate) fn put(&self, plugin: &str, bytes: Vec<u8>) -> String {
        let id = uuid::Uuid::new_v4().simple().to_string();
        let mut files = self.0.lock().unwrap();
        files.retain(|_, f| f.at.elapsed() < TTL);
        files.insert(id.clone(), Stored { plugin: plugin.to_owned(), at: Instant::now(), bytes: Arc::new(bytes) });
        while files.values().filter(|f| f.plugin == plugin).map(|f| f.bytes.len()).sum::<usize>() > MAX_BYTES {
            let oldest = files.iter().filter(|(key, f)| f.plugin == plugin && **key != id).min_by_key(|(_, f)| f.at).map(|(key, _)| key.clone());
            let Some(oldest) = oldest else { break };
            files.remove(&oldest);
        }
        id
    }

    pub(crate) fn read(&self, plugin: &str, id: &str) -> Option<Arc<Vec<u8>>> {
        self.0.lock().unwrap().get(id).filter(|f| f.plugin == plugin).map(|f| f.bytes.clone())
    }

    pub(crate) fn take(&self, plugin: &str, id: &str) -> Option<Vec<u8>> {
        let mut files = self.0.lock().unwrap();
        files.get(id).filter(|f| f.plugin == plugin)?;
        let stored = files.remove(id)?;
        Some(Arc::try_unwrap(stored.bytes).unwrap_or_else(|shared| shared.to_vec()))
    }
}

#[test]
fn cada_plugin_so_ve_o_que_e_dele() {
    let files = Files::default();
    let id = files.put("a", b"x".to_vec());
    assert!(files.read("b", &id).is_none() && files.take("b", &id).is_none());
    assert_eq!(files.read("a", &id).unwrap().as_slice(), b"x");
    assert_eq!(files.take("a", &id).unwrap(), b"x");
    assert!(files.take("a", &id).is_none());
}
