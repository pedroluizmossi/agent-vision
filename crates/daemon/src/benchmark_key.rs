//! Armazenamento local da chave dos benchmarks.

use std::sync::Mutex;
use std::path::{Path, PathBuf};
use serde::{Deserialize, Serialize};

/// A chave colada no app, com o host a que pertence.
#[derive(Clone, Deserialize, Serialize)]
pub(crate) struct StoredKey {
    pub(crate) host: String,
    pub(crate) key: String,
}

/// Onde a chave colada no app fica: arquivo 0600 numa pasta 0700, ao lado do banco. Banco em memória (testes)
/// guarda só em memória.
pub(crate) struct KeyStore {
    path: Option<PathBuf>,
    /// O que está no arquivo, lido na primeira vez.
    cache: Mutex<Option<Option<StoredKey>>>,
}

pub(crate) const MAX_KEY_CHARS: usize = 4096;

impl KeyStore {
    /// `file`: o nome do arquivo em `secrets/`.
    pub(crate) fn new(db: &Path, file: &str) -> Self {
        let path = crate::token::path_for(db).map(|token| token.with_file_name("secrets").join(file));
        Self { path, cache: Mutex::new(None) }
    }

    pub(crate) fn load(&self) -> anyhow::Result<Option<StoredKey>> {
        if let Some(cached) = self.cache.lock().unwrap().clone() {
            return Ok(cached);
        }
        let stored = match &self.path {
            Some(path) => crate::token::read_file(path)?
                .map(|text| serde_json::from_str::<StoredKey>(&text))
                .transpose()
                .map_err(|_| anyhow::anyhow!("o arquivo da chave salva está corrompido; salve a chave de novo"))?,
            None => None,
        };
        *self.cache.lock().unwrap() = Some(stored.clone());
        Ok(stored)
    }

    pub(crate) fn save(&self, stored: StoredKey) -> anyhow::Result<()> {
        if let Some(path) = &self.path {
            let dir = path.parent().expect("pasta dos segredos");
            std::fs::create_dir_all(dir)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
            }
            let tmp = crate::token::write_temp(path, &serde_json::to_string(&stored)?)?;
            if let Err(error) = std::fs::rename(&tmp, path) {
                let _ = std::fs::remove_file(&tmp);
                return Err(error.into());
            }
        }
        *self.cache.lock().unwrap() = Some(Some(stored));
        Ok(())
    }

    pub(crate) fn delete(&self) -> anyhow::Result<()> {
        if let Some(path) = &self.path {
            match std::fs::remove_file(path) {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(error.into()),
            }
        }
        *self.cache.lock().unwrap() = Some(None);
        Ok(())
    }
}
