//! Cofre de segredos: o valor fica no chaveiro do sistema (Credential Manager no Windows, Secret Service no
//! Linux), sob o serviço [`SERVICE`]; o banco guarda só o nome (`vault_names`, `av_core::store`).
//!
//! Regras:
//!
//! - **O valor nunca vai para log, banco, argv, evento, mensagem de erro ou `Debug`.** Ele só existe como
//!   [`Secret`], cujo `Debug` não mostra nada, e só sai do cofre para quem vai usá-lo (`credentials.rs`, que o
//!   guarda em memória por pouco tempo). Nenhuma listagem ([`Vault::list_names`]) devolve valor.
//! - **Nome válido** ([`av_core::connections::valid_vault_name`]): `^[A-Za-z][A-Za-z0-9_-]{0,63}$` ou escopado,
//!   `<fonte>/<app>/<nome>`. Todo método confere o nome antes de falar com o chaveiro.
//! - Falhas do chaveiro nunca mudam a origem da credencial.
//! - O chaveiro é uma interface de bloqueio (D-Bus no Linux): quem chama de código assíncrono usa
//!   `spawn_blocking`. O acesso fica atrás de [`SecretStore`] para os testes usarem um chaveiro falso: **nenhum
//!   teste fala com o chaveiro de verdade**.
//! - **Onde cada nome é usado** sai de [`uses`], que varre conexões, plugins e serviços; recurso novo que aceita um segredo
//!   do cofre acrescenta ali a própria varredura. O panorama ([`Vault::overview`]) junta os nomes registrados e
//!   os citados e diz quais faltam; as rotas ficam em `routes/vault.rs`, só do token mestre.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use av_core::connections::{Credential, CredentialSource, valid_vault_name};
use av_core::store::{VaultEvent, VaultName};
use av_core::{Manager, ManagerError};
use chrono::{DateTime, Utc};
use keyring_core::CredentialStore;
use serde::Serialize;

/// O serviço sob o qual os segredos ficam no chaveiro; o nome do segredo é o usuário da entrada.
pub(crate) const SERVICE: &str = "agent-vision";


/// O valor de um segredo. Sem `Display`, sem `Clone` e com um `Debug` que não mostra nada: o valor só sai por
/// [`Secret::expose`], e quem o chama assume a guarda.
pub(crate) struct Secret(String);

impl Secret {
    pub(crate) fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    pub(crate) fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret(<oculto>)")
    }
}

/// Por que uma operação do cofre falhou. Nenhuma mensagem leva um valor.
#[derive(Debug, thiserror::Error)]
pub(crate) enum VaultError {
    #[error("nome de segredo inválido: {0:?} (letras, números, _ e -, começando por letra, até 64 caracteres; ou <fonte>/<app>/<nome>)")]
    InvalidName(String),
    #[error("o valor do segredo está vazio")]
    EmptyValue,
    #[error("o valor do segredo tem um caractere nulo, que não cabe numa variável de ambiente")]
    NulValue,
    #[error("o segredo {0} não está definido")]
    Missing(String),
    /// Não há chaveiro neste sistema (ou ele está inacessível).
    #[error("o chaveiro do sistema não está disponível ({0})")]
    NoKeyring(String),
    /// O chaveiro existe, mas não para esta sessão: no Windows, o Gerenciador de Credenciais não atende um logon de rede (SSH).
    #[error("o chaveiro do sistema não atende esta sessão (um daemon aberto por SSH no Windows, por exemplo)")]
    NoSession,
    #[error("chaveiro bloqueado ou acesso negado")]
    Locked,
    #[error("o chaveiro recusou a operação: {0}")]
    Keyring(String),
    #[error("não deu para ler ou gravar os nomes do cofre: {0}")]
    Names(String),
}

/// O chaveiro: um valor por nome. Quem implementa devolve [`VaultError::NoKeyring`] quando o sistema não tem um.
pub(crate) trait SecretStore: Send + Sync {
    /// Grava (ou troca) o valor do segredo `name`.
    fn set(&self, name: &str, value: &str) -> Result<(), VaultError>;
    /// O valor, ou `None` se o nome não foi definido.
    fn get(&self, name: &str) -> Result<Option<Secret>, VaultError>;
    /// Apaga o segredo; um nome que não existe não é erro.
    fn delete(&self, name: &str) -> Result<(), VaultError>;
    /// Se o sistema tem o chaveiro. Sem ele, gravar falha.
    fn available(&self) -> bool {
        true
    }
}

/// Quanto esperar para tentar de novo um chaveiro que não abriu: sem um, cada nome do panorama faria a própria tentativa.
#[cfg_attr(test, allow(dead_code, reason = "os testes usam o chaveiro falso"))]
const REOPEN: Duration = Duration::from_secs(5);

/// A conexão com o chaveiro, aberta no primeiro uso e uma vez só. **Se ela falha, o primeiro uso depois de [`REOPEN`] tenta de novo**: o daemon
/// que sobe com o computador (`av daemon autostart`) pode chegar antes do chaveiro. É por isso que isto não usa o crate `keyring`, que guarda
/// a primeira falha até o processo acabar, e sim os que ele embrulha.
struct Connection {
    open: fn() -> keyring_core::Result<Arc<CredentialStore>>,
    pause: Duration,
    /// O chaveiro aberto, ou a hora da última falha.
    state: Mutex<Result<Arc<CredentialStore>, Option<Instant>>>,
}

impl Connection {
    const fn new(open: fn() -> keyring_core::Result<Arc<CredentialStore>>, pause: Duration) -> Self {
        Self { open, pause, state: Mutex::new(Err(None)) }
    }

    fn store(&self) -> keyring_core::Result<Arc<CredentialStore>> {
        // Presa durante a tentativa: quem chega junto espera por ela em vez de abrir outra.
        let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        match &*state {
            Ok(store) => return Ok(store.clone()),
            Err(Some(failed)) if failed.elapsed() < self.pause => return Err(keyring_core::Error::NoDefaultStore),
            Err(_) => {}
        }
        let opened = (self.open)();
        *state = opened.as_ref().map(Arc::clone).map_err(|_| Some(Instant::now()));
        opened.map_err(|_| keyring_core::Error::NoDefaultStore)
    }
}

#[cfg_attr(test, allow(dead_code, reason = "os testes usam o chaveiro falso"))]
static SYSTEM: Connection = Connection::new(
    || {
        #[cfg(unix)]
        let store = zbus_secret_service_keyring_store::Store::new()?;
        #[cfg(windows)]
        let store = windows_native_keyring_store::Store::new()?;
        Ok(store)
    },
    REOPEN,
);

/// O chaveiro do sistema, com o serviço sob o qual os segredos deste banco ficam.
pub(crate) struct KeyringStore {
    service: String,
    connection: &'static Connection,
}

impl KeyringStore {
    fn entry(&self, name: &str) -> Result<keyring_core::Entry, VaultError> {
        let store = self.connection.store().map_err(backend_error)?;
        keyring_core::Entry::new_in_store(&store, &self.service, name).map_err(backend_error)
    }
}

impl SecretStore for KeyringStore {
    fn set(&self, name: &str, value: &str) -> Result<(), VaultError> {
        self.entry(name)?.set_password(value).map_err(backend_error)
    }

    fn get(&self, name: &str) -> Result<Option<Secret>, VaultError> {
        match self.entry(name)?.get_password() {
            Ok(value) => Ok(Some(Secret::new(value))),
            Err(keyring_core::Error::NoEntry) => Ok(None),
            Err(error) => Err(backend_error(error)),
        }
    }

    fn delete(&self, name: &str) -> Result<(), VaultError> {
        match self.entry(name)?.delete_credential() {
            Ok(()) | Err(keyring_core::Error::NoEntry) => Ok(()),
            Err(error) => Err(backend_error(error)),
        }
    }

    fn available(&self) -> bool {
        self.connection.store().is_ok()
    }
}

/// O erro do chaveiro nunca repassa detalhes do backend. As variantes de leitura malformada
/// (`BadEncoding`, `BadDataFormat`) carregam os bytes do segredo, e nada delas vai para a mensagem.
fn backend_error(error: keyring_core::Error) -> VaultError {
    use keyring_core::Error;
    match error {
        Error::NoDefaultStore => VaultError::NoKeyring("o sistema não tem um chaveiro padrão".into()),
        Error::NoStorageAccess(inner) if no_logon_session(inner.as_ref()) => VaultError::NoSession,
        Error::NoStorageAccess(_) => VaultError::Locked,
        Error::PlatformFailure(_) => VaultError::NoKeyring("falha da plataforma".into()),
        Error::TooLong(attr, max) => VaultError::Keyring(format!("{attr} passa do limite de {max} caracteres do chaveiro")),
        Error::BadEncoding(_) | Error::BadDataFormat(..) => VaultError::Keyring("o valor guardado não é um texto válido".into()),
        _ => VaultError::Keyring("operação não aceita pelo chaveiro".into()),
    }
}

/// O erro 1312 do Windows. O crate o devolve na mesma variante do chaveiro trancado, com um tipo que não exporta: só o texto os
/// separa. Se o texto mudar, volta a contar como trancado, que é erro, e não um segredo noutro lugar.
fn no_logon_session(inner: &(dyn std::error::Error + Send + Sync + 'static)) -> bool {
    inner.to_string().contains("ERROR_NO_SUCH_LOGON_SESSION")
}

/// Onde ficam os nomes (a tabela `vault_names`): nunca o valor.
pub(crate) trait Names: Send + Sync {
    fn add(&self, name: &str) -> anyhow::Result<()>;
    fn remove(&self, name: &str) -> anyhow::Result<()>;
    fn list(&self) -> anyhow::Result<Vec<VaultName>>;
    /// O histórico do nome (ação e hora), do mais novo ao mais antigo.
    fn history(&self, name: &str) -> anyhow::Result<Vec<VaultEvent>>;
}

impl Names for av_core::Manager {
    fn history(&self, name: &str) -> anyhow::Result<Vec<VaultEvent>> {
        Ok(self.vault_history(name)?)
    }

    fn add(&self, name: &str) -> anyhow::Result<()> {
        Ok(self.vault_add(name)?)
    }

    fn remove(&self, name: &str) -> anyhow::Result<()> {
        Ok(self.vault_remove(name).map(|_| ())?)
    }

    fn list(&self) -> anyhow::Result<Vec<VaultName>> {
        Ok(self.vault_names()?)
    }
}


pub(crate) struct Vault {
    secrets: Arc<dyn SecretStore>,

    names: Option<Arc<dyn Names>>,
}

impl fmt::Debug for Vault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Vault").field("service", &SERVICE).finish_non_exhaustive()
    }
}

impl Vault {
    // O ponto do domínio não pertence à gramática dos nomes públicos. Nenhum consumidor
    // genérico (conexão, plugin ou serviço) pode selecionar essa credencial.
    pub(crate) fn host_key(&self, host: &str) -> Result<Option<Secret>, VaultError> {
        self.secrets.get(host)
    }

    pub(crate) fn set_host_key(&self, host: &str, value: &str) -> Result<(), VaultError> {
        self.secrets.set(host, value)
    }

    pub(crate) fn delete_host_key(&self, host: &str) -> Result<(), VaultError> {
        self.secrets.delete(host)
    }

    /// O segredo que um plugin declarou (ADR 0118). O ponto, como no domínio, deixa o nome fora da gramática pública: nem outro
    /// plugin, nem uma conexão ou um serviço conseguem citá-lo.
    fn plugin_entry(plugin: &str, name: &str) -> String {
        format!("plugin.{plugin}.{name}")
    }

    pub(crate) fn plugin_secret(&self, plugin: &str, name: &str) -> Result<Option<Secret>, VaultError> {
        self.secrets.get(&Self::plugin_entry(plugin, name))
    }

    pub(crate) fn set_plugin_secret(&self, plugin: &str, name: &str, value: &str) -> Result<(), VaultError> {
        self.secrets.set(&Self::plugin_entry(plugin, name), value)
    }

    pub(crate) fn delete_plugin_secret(&self, plugin: &str, name: &str) -> Result<(), VaultError> {
        self.secrets.delete(&Self::plugin_entry(plugin, name))
    }

    /// Os segredos da ligação com outras máquinas (`machines/secrets.rs`), também fora da gramática pública.
    pub(crate) fn machine_secret(&self, name: &str) -> Result<Option<Secret>, VaultError> {
        self.secrets.get(&format!("machines.{name}"))
    }

    pub(crate) fn set_machine_secret(&self, name: &str, value: &str) -> Result<(), VaultError> {
        self.secrets.set(&format!("machines.{name}"), value)
    }

    pub(crate) fn delete_machine_secret(&self, name: &str) -> Result<(), VaultError> {
        self.secrets.delete(&format!("machines.{name}"))
    }

    pub(crate) fn new(secrets: Arc<dyn SecretStore>) -> Self {
        Self { secrets, names: None }
    }

    /// O cofre do sistema (o chaveiro nativo). Não abre nada até o primeiro uso. Nos testes, um chaveiro falso
    /// por banco ([`fake::keyring_of`]), para nenhum teste (o das rotas, o das conexões) falar com o chaveiro de verdade.
    pub(crate) fn system(db: &std::path::Path) -> Self {
        #[cfg(not(test))]
        let secrets: Arc<dyn SecretStore> = {
            use sha2::{Digest, Sha256};
            let path = av_core::paths::canonicalize(db).unwrap_or_else(|_| db.to_owned());
            let id = Sha256::digest(path.as_os_str().as_encoded_bytes());
            use std::fmt::Write;
            let mut service = SERVICE.to_owned();
            for byte in id { write!(service, "{byte:02x}").unwrap(); }
            Arc::new(KeyringStore { service, connection: &SYSTEM })
        };
        #[cfg(test)]
        let secrets: Arc<dyn SecretStore> = fake::keyring_of(db);
        Self::new(secrets)
    }

    /// Com o registro dos nomes: [`Vault::set`] e [`Vault::delete`] o mantêm e [`Vault::list_names`] o lê.
    pub(crate) fn with_names(mut self, names: Arc<dyn Names>) -> Self {
        self.names = Some(names);
        self
    }


    pub(crate) fn get(&self, name: &str) -> Result<Secret, VaultError> {
        check_name(name)?;
        match self.secrets.get(name) {
            Ok(Some(secret)) => Ok(secret),
            Ok(None) => Err(VaultError::Missing(name.to_owned())),

            Err(error) => Err(error),
        }
    }


    pub(crate) fn set(&self, name: &str, value: &str) -> Result<(), VaultError> {
        check_name(name)?;
        if value.trim().is_empty() {
            return Err(VaultError::EmptyValue);
        }
        if value.contains('\0') {
            return Err(VaultError::NulValue);
        }
        self.secrets.set(name, value)?;
        if let Some(names) = &self.names {
            names.add(name).map_err(|e| VaultError::Names(format!("{e:#}")))?;
        }
        Ok(())
    }

    /// Apaga o valor e tira o nome do registro. Um nome que não existe não é erro.
    pub(crate) fn delete(&self, name: &str) -> Result<(), VaultError> {
        check_name(name)?;
        self.secrets.delete(name)?;
        if let Some(names) = &self.names {
            names.remove(name).map_err(|e| VaultError::Names(format!("{e:#}")))?;
        }
        Ok(())
    }

    #[cfg(test)]
    pub(crate) fn exists(&self, name: &str) -> Result<bool, VaultError> {
        match self.get(name) {
            Ok(_) => Ok(true),
            Err(VaultError::Missing(_) | VaultError::NoKeyring(_)) => Ok(false),
            Err(error) => Err(error),
        }
    }

    /// Os nomes registrados, sem valor (o tipo nem tem onde levá-lo).
    pub(crate) fn list_names(&self) -> Result<Vec<VaultName>, VaultError> {
        match &self.names {
            Some(names) => names.list().map_err(|e| VaultError::Names(format!("{e:#}"))),
            None => Ok(Vec::new()),
        }
    }

    /// O histórico de um nome: só a ação e a hora, nunca o valor. Um nome que nunca teve registro devolve a lista vazia.
    pub(crate) fn history(&self, name: &str) -> Result<Vec<VaultEvent>, VaultError> {
        check_name(name)?;
        match &self.names {
            Some(names) => names.history(name).map_err(|e| VaultError::Names(format!("{e:#}"))),
            None => Ok(Vec::new()),
        }
    }

    /// Se há chaveiro neste sistema.
    pub(crate) fn has_keyring(&self) -> bool {
        self.secrets.available()
    }

    /// O panorama do cofre (`GET /api/vault`): os nomes registrados e os citados em `uses`, cada um com os usos
    /// e se tem valor, e os citados que faltam. Pergunta ao chaveiro por nome, mas nunca guarda um valor.
    pub(crate) fn overview(&self, uses: &Uses) -> Result<VaultOverview, VaultError> {
        let mut names: BTreeMap<String, Option<VaultName>> =
            self.list_names()?.into_iter().map(|n| (n.name.clone(), Some(n))).collect();
        for name in uses.keys() {
            names.entry(name.clone()).or_insert(None);
        }
        let secrets: Vec<VaultEntry> = names.into_iter().map(|(name, registered)| self.describe(name, registered, uses)).collect();
        let missing = secrets.iter().filter(|e| e.state == "missing" && !e.used_by.is_empty()).map(|e| e.name.clone()).collect();
        Ok(VaultOverview { keyring: self.has_keyring(), secrets, missing })
    }

    /// A entrada de um nome, como no panorama.
    pub(crate) fn entry(&self, name: &str, uses: &Uses) -> Result<VaultEntry, VaultError> {
        check_name(name)?;
        let registered = self.list_names()?.into_iter().find(|n| n.name == name);
        Ok(self.describe(name.to_owned(), registered, uses))
    }

    /// Falha de acesso é diferente de um segredo ausente.
    fn describe(&self, name: String, registered: Option<VaultName>, uses: &Uses) -> VaultEntry {
        let state = match self.get(&name) {
            Ok(_) => "defined",
            Err(VaultError::Missing(_)) => "missing",
            Err(VaultError::Locked) => "locked",
            Err(_) => "unavailable",
        };
        VaultEntry {
            defined: state == "defined",
            state,
            used_by: uses.get(&name).cloned().unwrap_or_default(),

            name,
            created_at: registered.as_ref().map(|n| n.created_at),
            changed_at: registered.and_then(|n| n.changed_at),
        }
    }
}

/// Quem cita um nome do cofre.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct VaultUse {
    /// O tipo de quem cita ([`USE_CONNECTION`]...).
    pub(crate) kind: &'static str,
    pub(crate) name: String,
}

/// Uma conexão cuja credencial é o segredo.
pub(crate) const USE_CONNECTION: &str = "connection";

/// Os usos de cada nome citado.
pub(crate) type Uses = BTreeMap<String, Vec<VaultUse>>;

/// Um nome do cofre, sem o valor.
#[derive(Debug, Serialize)]
pub(crate) struct VaultEntry {
    pub(crate) name: String,
    /// Quando o nome foi registrado; `None` para um nome só citado.
    pub(crate) created_at: Option<DateTime<Utc>>,
    /// A última troca de valor; `None` se nunca foi trocado (ou é só citado).
    pub(crate) changed_at: Option<DateTime<Utc>>,
    /// Se há valor (no chaveiro sem alternativa implícita).
    pub(crate) defined: bool,
    pub(crate) used_by: Vec<VaultUse>,
    pub(crate) state: &'static str,
}

/// O panorama do cofre.
#[derive(Debug, Serialize)]
pub(crate) struct VaultOverview {
    /// Se há chaveiro; sem ele, definir pelo app não funciona.
    pub(crate) keyring: bool,
    pub(crate) secrets: Vec<VaultEntry>,
    /// Os nomes citados sem valor.
    pub(crate) missing: Vec<String>,
}

/// Usos derivados das configurações efetivas. Acrescente aqui cada novo consumidor.
pub(crate) fn uses(manager: &Manager, plugins: &crate::plugins::Registry) -> Result<Uses, ManagerError> {
    let mut uses = Uses::new();
    for connection in manager.connections()? {
        if let Some(Credential { source: CredentialSource::Vault { name }, .. }) = connection.credential {
            uses.entry(name).or_default().push(VaultUse { kind: USE_CONNECTION, name: connection.name });
        }
    }
    for service in manager.services(None)? {
        for (key, name) in service.input.vault_env.unwrap_or_default() {
            uses.entry(name).or_default().push(VaultUse {
                kind: "service", name: format!("{} · {} · {}", service.input.name, key, service.project_id),
            });
        }
    }
    for plugin in plugins.approved(manager).map_err(|_| ManagerError::Invalid("não foi possível verificar as credenciais dos plugins".into()))? {
        let policy = plugin.extensions;
        let grants = policy.http.iter().filter_map(|g| g.auth.as_ref()).map(|a| &a.source);
        for source in policy.credentials.values().chain(policy.projects.values().flat_map(|p| p.credentials.values())).chain(grants) {
            if let CredentialSource::Vault { name } = source {
                let entry = VaultUse { kind: "plugin", name: plugin.manifest.id.clone() };
                let group = uses.entry(name.clone()).or_default();
                if !group.contains(&entry) { group.push(entry); }
            }
        }
    }
    Ok(uses)
}

fn check_name(name: &str) -> Result<(), VaultError> {
    if valid_vault_name(name) { Ok(()) } else { Err(VaultError::InvalidName(name.to_owned())) }
}



/// Um chaveiro em memória para os testes do cofre e de quem o usa.
#[cfg(test)]
pub(crate) mod fake {
    use std::collections::HashMap;
    use std::sync::Mutex;

    use super::*;

    static KEYRINGS: Mutex<Vec<(std::path::PathBuf, Arc<FakeSecrets>)>> = Mutex::new(Vec::new());

    /// O chaveiro falso do banco `db`: o mesmo entre duas subidas, como o de verdade. Banco em memória ganha um novo a cada vez.
    pub(crate) fn keyring_of(db: &std::path::Path) -> Arc<FakeSecrets> {
        if db.as_os_str().is_empty() {
            return Arc::default();
        }
        let mut all = KEYRINGS.lock().unwrap();
        if let Some((_, found)) = all.iter().find(|(path, _)| path == db) {
            return found.clone();
        }
        let new = Arc::<FakeSecrets>::default();
        all.push((db.to_owned(), new.clone()));
        new
    }

    /// Troca o chaveiro de `db` (sem chaveiro, trancado) para as próximas subidas.
    pub(crate) fn set_keyring(db: &std::path::Path, keyring: FakeSecrets) {
        let mut all = KEYRINGS.lock().unwrap();
        all.retain(|(path, _)| path != db);
        all.push((db.to_owned(), Arc::new(keyring)));
    }

    #[derive(Default)]
    pub(crate) struct FakeSecrets {
        values: Mutex<HashMap<String, String>>,
        /// Quantas vezes `get` foi chamado (para conferir o cache de `credentials.rs`).
        pub(crate) reads: Mutex<usize>,
        /// Sem chaveiro: toda operação devolve [`VaultError::NoKeyring`].
        pub(crate) missing_keyring: bool,
        /// O que toda operação devolve enquanto o chaveiro existe e não atende.
        pub(crate) trouble: Mutex<Option<fn() -> VaultError>>,
    }

    impl FakeSecrets {
        pub(crate) fn without_keyring() -> Self {
            Self { missing_keyring: true, ..Self::default() }
        }

        pub(crate) fn locked() -> Self {
            let fake = Self::default();
            fake.trouble(Some(|| VaultError::Locked));
            fake
        }

        /// Passa a falhar assim, ou volta a atender, sem perder o que guardava.
        pub(crate) fn trouble(&self, trouble: Option<fn() -> VaultError>) {
            *self.trouble.lock().unwrap() = trouble;
        }

        pub(crate) fn with(name: &str, value: &str) -> Self {
            let fake = Self::default();
            fake.values.lock().unwrap().insert(name.to_owned(), value.to_owned());
            fake
        }

        pub(crate) fn put(&self, name: &str, value: &str) {
            self.values.lock().unwrap().insert(name.to_owned(), value.to_owned());
        }

        fn gate(&self) -> Result<(), VaultError> {
            if let Some(trouble) = *self.trouble.lock().unwrap() {
                return Err(trouble());
            }
            if self.missing_keyring { Err(VaultError::NoKeyring("sem chaveiro (teste)".into())) } else { Ok(()) }
        }
    }

    impl SecretStore for FakeSecrets {
        fn set(&self, name: &str, value: &str) -> Result<(), VaultError> {
            self.gate()?;
            self.values.lock().unwrap().insert(name.to_owned(), value.to_owned());
            Ok(())
        }

        fn get(&self, name: &str) -> Result<Option<Secret>, VaultError> {
            self.gate()?;
            *self.reads.lock().unwrap() += 1;
            Ok(self.values.lock().unwrap().get(name).cloned().map(Secret::new))
        }

        fn delete(&self, name: &str) -> Result<(), VaultError> {
            self.gate()?;
            self.values.lock().unwrap().remove(name);
            Ok(())
        }

        fn available(&self) -> bool {
            !self.missing_keyring
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::fake::FakeSecrets;
    use super::*;

    const VALUE: &str = "valor-super-secreto-123";


    fn manager() -> av_core::Manager {
        av_core::Manager::new(av_core::Store::in_memory().unwrap()).unwrap()
    }

    fn vault(secrets: FakeSecrets) -> (Vault, Arc<FakeSecrets>, Arc<av_core::Manager>) {
        let secrets = Arc::new(secrets);
        let store = Arc::new(manager());
        let vault = Vault::new(secrets.clone()).with_names(store.clone());
        (vault, secrets, store)
    }

    #[test]
    fn nome_invalido_recusado_e_escopado_aceito() {
        let (vault, secrets, store) = vault(FakeSecrets::default());
        for bad in ["", "1jira", "_jira", "a b", "a.b", "../etc", "a/b", "a/b/c/d", "a//c", &"x".repeat(65)] {
            assert!(matches!(vault.set(bad, VALUE), Err(VaultError::InvalidName(_))), "{bad}");
            assert!(matches!(vault.get(bad), Err(VaultError::InvalidName(_))), "{bad}");
            assert!(matches!(vault.delete(bad), Err(VaultError::InvalidName(_))), "{bad}");
        }
        assert_eq!(*secrets.reads.lock().unwrap(), 0, "nome inválido nem chega ao chaveiro");
        assert!(store.vault_names().unwrap().is_empty());

        for ok in ["jira", "Jira-token_2", "loja/dify/api_key"] {
            vault.set(ok, VALUE).unwrap();
            assert_eq!(vault.get(ok).unwrap().expose(), VALUE, "{ok}");
        }
    }

    #[test]
    fn define_troca_apaga_e_registra_o_nome() {
        let (vault, _, store) = vault(FakeSecrets::default());
        assert!(!vault.exists("jira").unwrap());
        assert!(matches!(vault.get("jira"), Err(VaultError::Missing(name)) if name == "jira"));

        vault.set("jira", VALUE).unwrap();
        vault.set("jira", "outro-valor").unwrap();
        assert_eq!(vault.get("jira").unwrap().expose(), "outro-valor");
        assert!(vault.exists("jira").unwrap());
        assert_eq!(store.vault_names().unwrap().len(), 1, "trocar o valor não duplica o nome");

        assert!(matches!(vault.set("vazio", "  \n"), Err(VaultError::EmptyValue)));
        assert!(matches!(vault.set("nulo", "a\0b"), Err(VaultError::NulValue)));
        assert!(!vault.exists("vazio").unwrap());

        vault.delete("jira").unwrap();
        vault.delete("jira").unwrap();
        assert!(!vault.exists("jira").unwrap());
        assert!(store.vault_names().unwrap().is_empty());
    }

    #[test]
    fn sem_chaveiro_falha_sem_trocar_a_origem() {
        let (v, _, _) = vault(FakeSecrets::without_keyring());
        assert!(matches!(v.get("jira"), Err(VaultError::NoKeyring(_))));
        assert!(v.set("jira", VALUE).is_err());
    }

    #[test]
    fn list_names_nunca_traz_valor() {
        let (vault, _, _) = vault(FakeSecrets::default());
        assert!(vault.list_names().unwrap().is_empty());
        vault.set("jira", VALUE).unwrap();
        vault.set("loja/dify/api_key", VALUE).unwrap();
        let names = vault.list_names().unwrap();
        assert_eq!(names.iter().map(|n| n.name.as_str()).collect::<Vec<_>>(), ["jira", "loja/dify/api_key"]);
        assert!(!format!("{names:?}").contains(VALUE));
        // Sem o registro dos nomes, a lista é vazia: o cofre não sai perguntando ao chaveiro.
        assert!(Vault::new(Arc::new(FakeSecrets::with("jira", VALUE))).list_names().unwrap().is_empty());
    }

    #[test]
    fn a_credencial_de_um_dominio_de_plugin_conta_como_uso_do_cofre() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("jira");
        std::fs::create_dir_all(dir.join("bin")).unwrap();
        std::fs::write(dir.join("bin/plugin"), "#!/bin/sh\n").unwrap();
        std::fs::write(dir.join("plugin.toml"), "id = \"jira\"\nname = \"Jira\"\nversion = \"0.1.0\"\napi = 1\ncommand = [\"bin/plugin\"]\n\n[contributes]\nevents = true\n\n[permissions]\nnetwork = true\n").unwrap();
        let registry = crate::plugins::Registry::new(Some(tmp.path().to_owned()));
        let manager = manager();
        let digest = registry.get(&manager, "jira").unwrap().digest;
        registry.enable(&manager, "jira", serde_json::from_value(serde_json::json!({ "network": true, "command": ["bin/plugin"], "digest": digest })).unwrap()).unwrap();
        let policy = serde_json::from_value(serde_json::json!({
            "http": [{ "host": "empresa.atlassian.net", "auth": { "source": { "from": "vault", "name": "jira-token" } } }]
        })).unwrap();
        registry.extensions(&manager, "jira", Some(policy)).unwrap();
        let uses = uses(&manager, &registry).unwrap();
        assert_eq!(uses.get("jira-token"), Some(&vec![VaultUse { kind: "plugin", name: "jira".into() }]));
    }

    #[test]
    fn panorama_junta_registrados_e_citados() {

        let names = Arc::new(manager());
        let uses: Uses = [("jira".to_owned(), vec![VaultUse { kind: USE_CONNECTION, name: "jira".into() }]), ("falta".to_owned(), vec![VaultUse { kind: USE_CONNECTION, name: "outra".into() }])].into();


        // Com chaveiro: um nome registrado sem uso não falta.
        let vault = Vault::new(Arc::new(FakeSecrets::default())).with_names(names);
        vault.set("solto", VALUE).unwrap();
        let overview = vault.overview(&uses).unwrap();
        assert!(overview.keyring);
        assert_eq!(overview.secrets.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), ["falta", "jira", "solto"]);
        assert_eq!(overview.missing, ["falta", "jira"], "com chaveiro, a variável não conta");
        let solto = vault.entry("solto", &uses).unwrap();
        assert!(solto.defined && solto.created_at.is_some() && solto.used_by.is_empty());
    }

    #[test]
    fn debug_nao_mostra_valor() {
        let secret = Secret::new(VALUE);
        assert!(!format!("{secret:?}").contains(VALUE));
        assert!(!format!("{secret:#?}").contains(VALUE));
        assert!(!format!("{:?}", Some(&secret)).contains(VALUE));

        let (vault, _, _) = vault(FakeSecrets::with("jira", VALUE));
        assert!(!format!("{vault:?}").contains(VALUE));
        let result = vault.get("jira");
        assert!(!format!("{result:?}").contains(VALUE));
        for error in [vault.set("1x", VALUE).unwrap_err(), vault.get("nao_existe").unwrap_err(), VaultError::Keyring(backend_text())] {
            assert!(!format!("{error:?} {error}").contains(VALUE));
        }
    }

    fn backend_text() -> String {
        match backend_error(keyring_core::Error::BadEncoding(VALUE.as_bytes().to_vec())) {
            VaultError::Keyring(text) => text,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn o_chaveiro_que_abre_depois_do_daemon_passa_a_atender() {
        static TRIES: AtomicUsize = AtomicUsize::new(0);
        fn late() -> keyring_core::Result<Arc<CredentialStore>> {
            match TRIES.fetch_add(1, Ordering::SeqCst) {
                0 | 1 => Err(keyring_core::Error::NoDefaultStore),
                _ => Ok(keyring_core::mock::Store::new()?),
            }
        }
        static HASTY: Connection = Connection::new(late, Duration::from_secs(3600));
        static LATE: Connection = Connection::new(late, Duration::ZERO);
        let ring = |connection| KeyringStore { service: SERVICE.into(), connection };

        // Logo depois de uma falha, não insiste.
        assert!(matches!(ring(&HASTY).get("a"), Err(VaultError::NoKeyring(_))));
        assert!(!ring(&HASTY).available());
        assert_eq!(TRIES.load(Ordering::SeqCst), 1);

        assert!(matches!(ring(&LATE).get("a"), Err(VaultError::NoKeyring(_))));
        ring(&LATE).set("a", VALUE).unwrap();
        assert!(ring(&LATE).available());
        assert_eq!(ring(&LATE).get("a").unwrap().unwrap().expose(), VALUE);
        assert_eq!(TRIES.load(Ordering::SeqCst), 3, "aberto, continua o mesmo");
    }

    #[test]
    fn erro_do_chaveiro_nao_repassa_bytes_do_valor() {
        let bad = backend_error(keyring_core::Error::BadDataFormat(VALUE.as_bytes().to_vec(), "x".into()));
        assert!(!format!("{bad:?} {bad}").contains(VALUE));
        assert!(matches!(backend_error(keyring_core::Error::NoDefaultStore), VaultError::NoKeyring(_)));
        assert!(matches!(backend_error(keyring_core::Error::TooLong("password".into(), 10)), VaultError::Keyring(_)));
    }

    /// O texto é o do `PlatformError` do `windows-native-keyring-store`, que só existe no Windows.
    #[test]
    fn a_sessao_sem_chaveiro_nao_e_chaveiro_trancado_nem_outra_falha() {
        let no_access = |text: &str| backend_error(keyring_core::Error::NoStorageAccess(text.into()));
        assert!(matches!(no_access("Windows ERROR_NO_SUCH_LOGON_SESSION"), VaultError::NoSession));
        assert!(matches!(no_access("SS error: prompt dismissed"), VaultError::Locked));
        assert!(matches!(backend_error(keyring_core::Error::PlatformFailure("Windows error code 5".into())), VaultError::NoKeyring(_)));
    }
}
