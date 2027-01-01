//! Outras máquinas (ADR 0125): a identidade deste daemon e o que o banco guarda da ligação. **Sem rede e sem segredo**: quem liga,
//! atende e guarda o token é o daemon (`av-daemon`, `machines/`); aqui só entram hashes, a impressão do certificado e onde o segredo ficou.
//!
//! # Identidade
//!
//! Um daemon é `(machine_id, generation)`. Ela só nasce no primeiro uso ([`ensure`]): quem não liga máquinas não ganha arquivo nenhum.
//! Daí em diante, a cada subida ([`check`]), o banco diz quem era e duas testemunhas de fora dele dizem se ainda é:
//!
//! - **A marca**, um valor ao acaso no banco e no arquivo `machine-mark-<banco>`, ao lado dele ([`file_beside`]). Ela troca a cada subida
//!   e a cada parada limpa ([`seal`]). Banco com marca diferente da do arquivo é um banco trocado por outro: `generation` nova ([`Continuity::Restored`]).
//! - **O computador**, o identificador do sistema junto com o caminho do banco, guardado só como hash. Mudou: a pasta foi copiada, e
//!   `machine_id` e `generation` são novos ([`Continuity::Copied`]). A exceção é o computador que não tinha identificador e passou a ter: com
//!   a marca certa e o mesmo caminho, é o mesmo.
//!
//! A troca da marca são três passos (a próxima no banco, o arquivo, a atual no banco): uma queda no meio deixa o arquivo igual à
//! atual ou à próxima, e a subida seguinte ainda reconhece o banco.
//!
//! # O que isto não vê
//!
//! - A pasta inteira restaurada no mesmo lugar: a marca volta junto com o banco.
//! - Um banco copiado com o daemon no ar e devolvido depois de uma queda (sem parada limpa), antes de outra subida.
//! - Uma cópia entre dois sistemas sem `/etc/machine-id` (containers) no mesmo caminho, ou de um sem para um com. Com a mesma identificação
//!   nos dois, também.
//!
//! No sentido contrário, mover a pasta de lugar, reinstalar o sistema e trocar a imagem de um container por outra com um `/etc/machine-id`
//! diferente (ou sem ele, se a anterior tinha) contam como cópia, e uma queda de energia que desfaz as últimas gravações do banco conta como
//! restauração. Na dúvida, a identidade muda: pedir um convite de novo custa menos que dois com o mesmo nome.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use anyhow::Context;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sha2::Digest;
use uuid::Uuid;

use crate::store::Store;

/// O arquivo da marca.
const MARK_FILE: &str = "machine-mark";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Identity {
    pub machine_id: Uuid,
    pub generation: Uuid,
}

impl Identity {
    fn new() -> Self {
        Self { machine_id: Uuid::new_v4(), generation: Uuid::new_v4() }
    }
}

/// O que a subida achou do banco.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Continuity {
    Same,
    Restored,
    Copied,
}

/// A identidade como fica no banco.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Record {
    #[serde(flatten)]
    identity: Identity,
    mark: String,
    /// A marca que o arquivo ganha durante a troca.
    #[serde(default)]
    next: Option<String>,
    /// Hash do computador e do caminho. `None` se nunca deu para ler.
    #[serde(default)]
    host: Option<String>,
}

impl Record {
    pub(crate) fn generation(&self) -> Uuid {
        self.identity.generation
    }
}

/// O identificador do sistema, sem hash. Não sai deste módulo a não ser para os testes do daemon escolherem outro "computador".
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Host {
    Known(String),
    /// O sistema não tem um (container).
    Absent,
    /// Não deu para ler agora: a comparação fica para a próxima.
    Unreadable,
}

impl Host {
    #[cfg(unix)]
    pub fn current() -> Self {
        match std::fs::read_to_string("/etc/machine-id") {
            // `uninitialized`: a imagem ainda não passou pela primeira subida do systemd.
            Ok(id) if !matches!(id.trim(), "" | "uninitialized") => Self::Known(id.trim().to_owned()),
            Ok(_) => Self::Absent,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Self::Absent,
            Err(_) => Self::Unreadable,
        }
    }

    /// `MachineGuid`, que o Windows cria na instalação.
    #[cfg(windows)]
    pub fn current() -> Self {
        use windows_sys::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RRF_SUBKEY_WOW6464KEY, RegGetValueW};
        let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
        let (key, value) = (wide("SOFTWARE\\Microsoft\\Cryptography"), wide("MachineGuid"));
        let mut buffer = [0u16; 128];
        let mut bytes = std::mem::size_of_val(&buffer) as u32;
        // SAFETY: os textos terminam em zero e vivem até o fim da chamada, e `bytes` é o tamanho do `buffer`.
        let status = unsafe {
            RegGetValueW(
                HKEY_LOCAL_MACHINE,
                key.as_ptr(),
                value.as_ptr(),
                RRF_RT_REG_SZ | RRF_SUBKEY_WOW6464KEY,
                std::ptr::null_mut(),
                buffer.as_mut_ptr().cast(),
                &mut bytes,
            )
        };
        let end = buffer.iter().position(|c| *c == 0).unwrap_or(buffer.len());
        match String::from_utf16(&buffer[..end]) {
            Ok(id) if status == 0 && !id.trim().is_empty() => Self::Known(id.trim().to_owned()),
            _ => Self::Unreadable,
        }
    }

    fn hash(&self, db: &Path) -> Option<String> {
        let id = match self {
            Self::Known(id) => id.as_str(),
            Self::Absent => "",
            Self::Unreadable => return None,
        };
        let path = crate::paths::canonicalize(db).unwrap_or_else(|_| db.to_owned());
        let mut digest = sha2::Sha256::new();
        digest.update(b"agent-vision machine\0");
        digest.update(id.as_bytes());
        digest.update(b"\0");
        digest.update(path.as_os_str().as_encoded_bytes());
        Some(digest.finalize().iter().map(|b| format!("{b:02x}")).collect())
    }
}

/// Duas criações ou trocas ao mesmo tempo deixariam o arquivo com a marca de uma e o banco com a de outra.
static CHANGING: Mutex<()> = Mutex::new(());

/// A identidade, criada no primeiro uso.
pub(crate) fn ensure(store: &Store, db: &Path, host: &Host) -> anyhow::Result<Identity> {
    let _one = CHANGING.lock().unwrap_or_else(|p| p.into_inner());
    if let Some(record) = store.machine_identity()? {
        return Ok(record.identity);
    }
    let record = Record { identity: Identity::new(), mark: new_mark(), next: None, host: host.hash(db) };
    // O arquivo antes: banco com identidade e sem arquivo seria lido como restaurado.
    write_mark(db, &record.mark)?;
    store.set_machine_identity(&record)?;
    Ok(record.identity)
}

/// Confere a identidade na subida e troca a marca. `None` se ela ainda não existe.
pub(crate) fn check(store: &Store, db: &Path, host: &Host) -> anyhow::Result<Option<(Identity, Continuity)>> {
    let _one = CHANGING.lock().unwrap_or_else(|p| p.into_inner());
    let Some(mut record) = store.machine_identity()? else { return Ok(None) };
    let now = host.hash(db);
    // O computador ganhou um identificador que não tinha, e o caminho, que entra no hash, é o mesmo. Quem decide é a marca.
    let learned = matches!(host, Host::Known(_)) && record.host == Host::Absent.hash(db);
    let found = match (&record.host, &now) {
        (Some(before), Some(now)) if before != now && !learned => Continuity::Copied,
        _ if in_memory(db) => Continuity::Same,
        _ => match read_mark(db)? {
            Some(mark) if mark == record.mark || Some(&mark) == record.next.as_ref() => Continuity::Same,
            _ if learned => Continuity::Copied,
            _ => Continuity::Restored,
        },
    };
    match found {
        Continuity::Same => {}
        Continuity::Restored => record.identity.generation = Uuid::new_v4(),
        Continuity::Copied => record.identity = Identity::new(),
    }
    record.host = now.or(record.host);
    rotate(store, db, &mut record)?;
    Ok(Some((record.identity, found)))
}

/// Troca a marca na parada limpa: um banco copiado com este daemon no ar deixa de bater com o arquivo.
pub(crate) fn seal(store: &Store, db: &Path) -> anyhow::Result<()> {
    let _one = CHANGING.lock().unwrap_or_else(|p| p.into_inner());
    match store.machine_identity()? {
        Some(mut record) => rotate(store, db, &mut record),
        None => Ok(()),
    }
}

fn rotate(store: &Store, db: &Path, record: &mut Record) -> anyhow::Result<()> {
    let next = new_mark();
    record.next = Some(next.clone());
    store.set_machine_identity(record)?;
    write_mark(db, &next)?;
    record.mark = next;
    record.next = None;
    store.set_machine_identity(record)
}

fn new_mark() -> String {
    Uuid::new_v4().simple().to_string()
}

fn in_memory(db: &Path) -> bool {
    db.as_os_str().is_empty() || db == Path::new(":memory:")
}

/// O arquivo `kind` do banco `db`, na pasta dele. `None` para banco em memória. Leva o nome do banco, porque a mesma pasta pode ter mais de
/// um. O nome vem no fim para `agent-vision.db*`, que é como se copia um banco com o WAL, não levar junto a marca nem os segredos.
pub fn file_beside(db: &Path, kind: &str) -> Option<PathBuf> {
    let mut name = std::ffi::OsString::from(kind);
    name.push("-");
    name.push(db.file_name()?);
    (!in_memory(db)).then(|| db.with_file_name(name))
}

fn mark_path(db: &Path) -> Option<PathBuf> {
    file_beside(db, MARK_FILE)
}

fn read_mark(db: &Path) -> anyhow::Result<Option<String>> {
    let Some(path) = mark_path(db) else { return Ok(None) };
    match std::fs::read_to_string(&path) {
        Ok(text) => Ok(Some(text.trim().to_owned())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e).with_context(|| format!("falha ao ler {}", path.display())),
    }
}

fn write_mark(db: &Path, mark: &str) -> anyhow::Result<()> {
    let Some(path) = mark_path(db) else { return Ok(()) };
    let dir = db.parent().filter(|dir| !dir.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let write = || -> anyhow::Result<()> {
        let mut file = tempfile::Builder::new().prefix(".machine-mark-").tempfile_in(dir)?;
        file.write_all(mark.as_bytes())?;
        file.as_file().sync_all()?;
        file.persist(&path)?;
        Ok(())
    };
    write().with_context(|| format!("falha ao gravar {}", path.display()))
}

// ------------------------------------------------------------- o que o banco guarda da ligação

/// Onde o segredo ficou.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SecretPlace {
    Keyring,
    /// Um arquivo `0600` ao lado do banco, quando não há chaveiro.
    File,
}

/// Uma máquina que entrou neste central. Nome, sistema e versão são o que ela disse de si.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Machine {
    pub id: Uuid,
    /// Muda a cada convite usado: distingue quem saiu e entrou de novo (ADR 0126). Nulo nas que entraram antes deste campo.
    #[serde(default)]
    pub entry: Uuid,
    pub generation: Uuid,
    pub name: String,
    pub os: String,
    pub version: String,
    pub created_at: DateTime<Utc>,
    /// O último sinal dela.
    pub last_seen_at: Option<DateTime<Utc>>,
}

/// O que uma entrada pelo convite deu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Enrolled {
    Done,
    /// Código errado, vencido ou já usado: quem chama não diz qual.
    BadCode,
    Full,
}

/// O certificado do central. A chave fica no cofre.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Certificate {
    /// DER em base64.
    pub der: String,
    pub key: SecretPlace,
}

/// Por que a máquina parou de ligar. Só um convite novo resolve.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stopped {
    /// O central não conhece mais o token.
    Refused,
    /// Esta pasta de dados foi copiada de outro lugar.
    Copied,
    /// Quem atende no endereço não é mais o central do convite.
    OtherCentral,
}

/// O central a que esta máquina liga. O token fica no cofre.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Central {
    pub addr: String,
    /// SHA-256 do certificado, em hexadecimal.
    pub fingerprint: String,
    pub id: Uuid,
    pub name: String,
    pub joined_at: DateTime<Utc>,
    pub token: SecretPlace,
    #[serde(default)]
    pub stopped: Option<Stopped>,
}

impl Central {
    /// De quem são as liberações e as tarefas pedidas (ADR 0126): o id que o central informa **e** a impressão do certificado, a que o TLS confere.
    /// Quem aparece com o mesmo id e outro certificado é outro dono, e não vê nada do anterior.
    pub fn owner(&self) -> Uuid {
        let digest = sha2::Sha256::digest(format!("{}:{}", self.id, self.fingerprint.to_ascii_lowercase()));
        uuid::Builder::from_random_bytes(digest[..16].try_into().expect("o resumo tem 32 bytes")).into_uuid()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn host(id: &str) -> Host {
        Host::Known(id.into())
    }

    /// Copia o banco fechado para `to`, como manda a documentação: com o WAL aplicado e sem o do banco que sai.
    fn copy(from: &Path, to: &Path) {
        Store::open(from).unwrap().compact().unwrap();
        for side in ["-wal", "-shm"] {
            let mut name = to.as_os_str().to_owned();
            name.push(side);
            let _ = std::fs::remove_file(name);
        }
        std::fs::copy(from, to).unwrap();
    }

    #[test]
    fn reiniciar_mantem_restaurar_troca_a_geracao_e_copiar_troca_as_duas() {
        let dir = tempfile::tempdir().unwrap();
        let (db, backup) = (dir.path().join("av.db"), dir.path().join("backup"));
        let here = host("a");
        let boot = |host: &Host| check(&Store::open(&db).unwrap(), &db, host).unwrap();

        assert_eq!(boot(&here), None, "sem uso, sem identidade");
        assert!(!mark_path(&db).unwrap().exists());
        let first = ensure(&Store::open(&db).unwrap(), &db, &here).unwrap();
        assert_eq!(ensure(&Store::open(&db).unwrap(), &db, &here).unwrap(), first);
        for _ in 0..3 {
            assert_eq!(boot(&here), Some((first, Continuity::Same)));
        }

        copy(&db, &backup);
        assert_eq!(boot(&here), Some((first, Continuity::Same)));
        copy(&backup, &db);
        let (restored, found) = boot(&here).unwrap();
        assert_eq!((found, restored.machine_id), (Continuity::Restored, first.machine_id));
        assert_ne!(restored.generation, first.generation);
        assert_eq!(boot(&here), Some((restored, Continuity::Same)), "uma vez só");

        let (copied, found) = boot(&host("b")).unwrap();
        assert_eq!(found, Continuity::Copied);
        assert!(copied.machine_id != first.machine_id && copied.generation != restored.generation);
        assert_eq!(boot(&host("b")), Some((copied, Continuity::Same)));
        assert_eq!(boot(&Host::Unreadable), Some((copied, Continuity::Same)), "na falha de leitura, nada muda");
        assert_eq!(boot(&Host::Absent).unwrap().1, Continuity::Copied);
    }

    #[test]
    fn a_pasta_copiada_no_mesmo_computador_tambem_e_outra() {
        let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let (from, to) = (a.path().join("av.db"), b.path().join("av.db"));
        let first = ensure(&Store::open(&from).unwrap(), &from, &host("a")).unwrap();
        copy(&from, &to);
        std::fs::copy(mark_path(&from).unwrap(), mark_path(&to).unwrap()).unwrap();
        let (copied, found) = check(&Store::open(&to).unwrap(), &to, &host("a")).unwrap().unwrap();
        assert_eq!(found, Continuity::Copied);
        assert_ne!(copied.machine_id, first.machine_id);
    }

    #[test]
    fn o_computador_que_ganha_identificador_e_o_mesmo_se_a_marca_bate() {
        let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let (db, other) = (a.path().join("av.db"), b.path().join("av.db"));
        let boot = |db: &Path, host: &Host| check(&Store::open(db).unwrap(), db, host).unwrap().unwrap();
        let first = ensure(&Store::open(&db).unwrap(), &db, &Host::Absent).unwrap();

        // Noutro caminho continua sendo cópia, mesmo com a marca junto.
        copy(&db, &other);
        std::fs::copy(mark_path(&db).unwrap(), mark_path(&other).unwrap()).unwrap();
        assert_eq!(boot(&other, &host("a")).1, Continuity::Copied);

        assert_eq!(boot(&db, &host("a")), (first, Continuity::Same));
        assert_eq!(boot(&db, &host("a")), (first, Continuity::Same), "e passa a ser esse");
        assert_eq!(boot(&db, &host("b")).1, Continuity::Copied);

        // Sem a marca certa não há como saber.
        let absent = boot(&db, &Host::Absent).0;
        write_mark(&db, "outra").unwrap();
        let (copied, found) = boot(&db, &host("a"));
        assert_eq!(found, Continuity::Copied);
        assert_ne!(copied.machine_id, absent.machine_id);
    }

    #[test]
    fn dois_bancos_na_mesma_pasta_tem_cada_um_a_sua_marca() {
        let dir = tempfile::tempdir().unwrap();
        let here = host("a");
        let [x, y] = ["x.db", "y.db"].map(|name| dir.path().join(name));
        let [first_x, first_y] = [&x, &y].map(|db| ensure(&Store::open(db).unwrap(), db, &here).unwrap());
        for _ in 0..2 {
            for (db, first) in [(&x, first_x), (&y, first_y)] {
                assert_eq!(check(&Store::open(db).unwrap(), db, &here).unwrap(), Some((first, Continuity::Same)));
            }
        }
    }

    #[test]
    fn a_parada_limpa_denuncia_o_banco_copiado_com_o_daemon_no_ar() {
        let dir = tempfile::tempdir().unwrap();
        let (db, backup) = (dir.path().join("av.db"), dir.path().join("backup"));
        let here = host("a");
        ensure(&Store::open(&db).unwrap(), &db, &here).unwrap();
        check(&Store::open(&db).unwrap(), &db, &here).unwrap();
        copy(&db, &backup);
        seal(&Store::open(&db).unwrap(), &db).unwrap();
        copy(&backup, &db);
        assert_eq!(check(&Store::open(&db).unwrap(), &db, &here).unwrap().unwrap().1, Continuity::Restored);
    }

    #[test]
    fn a_queda_no_meio_da_troca_da_marca_nao_e_restauracao() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("av.db");
        let here = host("a");
        let store = Store::open(&db).unwrap();
        ensure(&store, &db, &here).unwrap();
        // Parou depois de anotar a próxima, e depois de gravar o arquivo.
        for file_written in [false, true] {
            let mut record = store.machine_identity().unwrap().unwrap();
            record.next = Some(new_mark());
            store.set_machine_identity(&record).unwrap();
            if file_written {
                write_mark(&db, record.next.as_ref().unwrap()).unwrap();
            }
            assert_eq!(check(&store, &db, &here).unwrap().unwrap().1, Continuity::Same);
        }
        std::fs::remove_file(mark_path(&db).unwrap()).unwrap();
        assert_eq!(check(&store, &db, &here).unwrap().unwrap().1, Continuity::Restored, "sem o arquivo não há como saber");
    }
}
