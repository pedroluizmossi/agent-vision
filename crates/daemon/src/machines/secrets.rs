//! Onde ficam a chave do certificado (central) e o token (máquina): no chaveiro do sistema, com nome fora da gramática pública do cofre.
//!
//! **O arquivo ao lado do banco é só para quando esta sessão não tem chaveiro**: Linux sem sessão gráfica, container e, no Windows, o
//! logon de rede de uma sessão SSH. Ele é `0600`; no Windows, vale a permissão da pasta, como no arquivo `token`. Chaveiro trancado e
//! qualquer outra falha são erro.
//!
//! O mesmo banco sobe ora com chaveiro, ora sem. Por isso o banco anota onde cada segredo ficou ([`SecretPlace`]), e **a leitura só
//! procura ali**: o que está no arquivo se lê com ou sem chaveiro, e o que está no chaveiro que esta sessão não alcança é um erro que diz
//! isso, e não um segredo que sumiu. Quem lê não grava outro por cima.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use av_core::machines::SecretPlace;

use crate::token;
use crate::vault::{Secret, Vault, VaultError};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Which {
    /// A chave do certificado do central, PKCS#8 em base64.
    Key,
    /// O token desta máquina no central dela.
    Token,
    /// Só para saber se dá para gravar antes de gastar um convite.
    Probe,
}

impl Which {
    fn name(self) -> &'static str {
        match self {
            Self::Key => "key",
            Self::Token => "token",
            Self::Probe => "probe",
        }
    }
}

#[derive(Clone)]
pub(super) struct Secrets {
    vault: Arc<Vault>,
    db: PathBuf,
}

const UNREACHABLE: &str = "ele está no chaveiro do sistema, que esta sessão não alcança; abra o daemon pela sua sessão normal do sistema, \
                           e não por SSH nem sem sessão gráfica";

impl Secrets {
    pub(super) fn new(vault: Arc<Vault>, db: &Path) -> Self {
        Self { vault, db: db.to_owned() }
    }

    fn file(&self, which: Which) -> Result<PathBuf, String> {
        token::sibling(&self.db, &format!("machine-{}", which.name())).ok_or_else(|| "sem chaveiro e sem pasta de dados para guardar o segredo".into())
    }

    fn remove_file(&self, which: Which) {
        if let Ok(path) = self.file(which)
            && let Err(e) = std::fs::remove_file(&path)
            && e.kind() != std::io::ErrorKind::NotFound
        {
            tracing::warn!("máquinas: não deu para apagar {}: {e}", path.display());
        }
    }

    fn put_now(&self, which: Which, value: &str) -> Result<SecretPlace, String> {
        if self.vault.has_keyring() {
            match self.vault.set_machine_secret(which.name(), value) {
                Ok(()) => {
                    self.remove_file(which);
                    return Ok(SecretPlace::Keyring);
                }
                Err(VaultError::NoSession) => {}
                Err(e) => return Err(e.to_string()),
            }
        }
        let path = self.file(which)?;
        token::write_temp(&path, value)
            .and_then(|tmp| {
                std::fs::rename(&tmp, &path).inspect_err(|_| {
                    let _ = std::fs::remove_file(&tmp);
                })?;
                Ok(())
            })
            .map_err(|e| format!("{e:#}"))?;
        if which != Which::Probe {
            tracing::warn!("máquinas: sem chaveiro neste sistema, um segredo ficou em {} (só o seu usuário lê)", path.display());
        }
        Ok(SecretPlace::File)
    }

    fn get_now(&self, which: Which, place: SecretPlace) -> Result<Option<Secret>, String> {
        match place {
            SecretPlace::Keyring if !self.vault.has_keyring() => Err(UNREACHABLE.into()),
            SecretPlace::Keyring => match self.vault.machine_secret(which.name()) {
                Err(VaultError::NoSession) => Err(UNREACHABLE.into()),
                found => found.map_err(|e| e.to_string()),
            },
            SecretPlace::File => Ok(token::read_file(&self.file(which)?).map_err(|e| format!("{e:#}"))?.map(Secret::new)),
        }
    }

    fn delete_now(&self, which: Which) -> Result<(), String> {
        self.remove_file(which);
        if !self.vault.has_keyring() {
            return Ok(());
        }
        match self.vault.delete_machine_secret(which.name()) {
            // O que houver lá já não serve: o banco deixa de apontar para ele.
            Ok(()) | Err(VaultError::NoSession) => Ok(()),
            Err(e) => Err(e.to_string()),
        }
    }

    /// O chaveiro bloqueia (D-Bus, pedido de senha): nunca numa thread do runtime.
    async fn run<T: Send + 'static>(&self, work: impl FnOnce(&Self) -> Result<T, String> + Send + 'static) -> Result<T, String> {
        let this = self.clone();
        tokio::task::spawn_blocking(move || work(&this)).await.unwrap_or_else(|_| Err("a consulta ao chaveiro foi interrompida".into()))
    }

    pub(super) async fn put(&self, which: Which, value: Secret) -> Result<SecretPlace, String> {
        self.run(move |s| s.put_now(which, value.expose())).await
    }

    pub(super) async fn get(&self, which: Which, place: SecretPlace) -> Result<Option<Secret>, String> {
        self.run(move |s| s.get_now(which, place)).await
    }

    pub(super) async fn delete(&self, which: Which) -> Result<(), String> {
        self.run(move |s| s.delete_now(which)).await
    }

    /// Grava e apaga um valor sem uso.
    pub(super) async fn probe(&self) -> Result<(), String> {
        self.run(|s| s.put_now(Which::Probe, "ok").and_then(|_| s.delete_now(Which::Probe))).await
    }

    /// Esta pasta veio de outro lugar: os segredos que vieram junto não são dela.
    pub(super) async fn clear(&self) {
        for which in [Which::Key, Which::Token] {
            if let Err(e) = self.delete(which).await {
                tracing::warn!("máquinas: um segredo da pasta copiada não foi apagado: {e}");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vault::fake::FakeSecrets;

    fn secrets(fake: FakeSecrets, db: &Path) -> Secrets {
        Secrets::new(Arc::new(Vault::new(Arc::new(fake))), db)
    }

    #[test]
    fn com_chaveiro_nao_ha_arquivo_e_trancado_e_erro() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("av.db");
        let open = secrets(FakeSecrets::default(), &db);
        assert_eq!(open.put_now(Which::Token, "t").unwrap(), SecretPlace::Keyring);
        assert_eq!(open.get_now(Which::Token, SecretPlace::Keyring).unwrap().unwrap().expose(), "t");
        open.delete_now(Which::Token).unwrap();
        assert!(open.get_now(Which::Token, SecretPlace::Keyring).unwrap().is_none());

        let locked = secrets(FakeSecrets::locked(), &db);
        assert!(locked.put_now(Which::Token, "t").unwrap_err().contains("bloqueado"));
        assert!(locked.get_now(Which::Token, SecretPlace::Keyring).unwrap_err().contains("bloqueado"));
        // Uma falha qualquer de um chaveiro que existe também não vira arquivo.
        let broken = FakeSecrets::default();
        broken.trouble(Some(|| VaultError::NoKeyring("falha da plataforma".into())));
        assert!(secrets(broken, &db).put_now(Which::Token, "t").is_err());
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    #[test]
    fn sem_chaveiro_o_arquivo_e_so_do_dono() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("av.db");
        let none = secrets(FakeSecrets::without_keyring(), &db);
        assert_eq!(none.put_now(Which::Token, "t").unwrap(), SecretPlace::File);
        assert_eq!(none.get_now(Which::Token, SecretPlace::File).unwrap().unwrap().expose(), "t");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(dir.path().join("machine-token")).unwrap().permissions().mode() & 0o777, 0o600);
        }
        assert!(none.get_now(Which::Token, SecretPlace::Keyring).is_err(), "estava no chaveiro: não sumiu, só não se alcança");
        none.delete_now(Which::Token).unwrap();
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
        assert!(secrets(FakeSecrets::without_keyring(), Path::new("")).put_now(Which::Token, "t").is_err());
    }
}
