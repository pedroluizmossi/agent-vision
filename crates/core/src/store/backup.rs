//! Cópia do banco antes das migrações, quando ele vai ser aberto por outra versão do agent-vision (ADR 0077) ou quando as mensagens dele
//! ainda vão ser convertidas ([`message_format::pending`]), seja qual for a versão.
//!
//! As migrações rodam ao abrir e não têm volta. A cópia fica em `<banco>.copies/<versão anterior>_<data>.db`, com as
//! [`KEEP`] mais novas.
//!
//! # Regras
//!
//! - **Sem cópia, sem migração**: se ela falha (disco cheio, pasta sem permissão), o banco não abre e nada nele muda. Quem
//!   preferir seguir sem ela sobe uma vez com `AV_DB_BACKUP=0`.
//! - A cópia sai pela API de backup do SQLite, que inclui o que ainda está no WAL. `VACUUM INTO` não serve: ele pode
//!   renumerar o `rowid`, e há consultas que dependem da ordem dele.
//! - Ela é gravada com outro nome e só ganha o definitivo depois de inteira e no disco.
//! - A versão que abriu o banco é gravada **depois** das migrações ([`opened`]). Até lá, [`PENDING`] diz qual cópia já foi
//!   feita para esta troca: um daemon que falha ao migrar e é religado várias vezes não refaz a cópia de um banco migrado
//!   pela metade, nem empurra a boa para fora da rotação.
//! - Só os arquivos com o nome exato daqui são apagados: as cópias antigas e a parcial de um daemon encerrado no meio dela.

use std::path::{Path, PathBuf};

use anyhow::Context;
use chrono::{NaiveDateTime, Utc};
use rusqlite::{Connection, OptionalExtension};

use super::{has_table, message_format};

/// Quantas cópias ficam.
const KEEP: usize = 3;
/// Em `settings`: a versão do agent-vision que abriu o banco por último.
const VERSION_KEY: &str = "opened_by_version";
/// Na pasta das cópias: a troca de versão em andamento e a cópia dela.
const PENDING: &str = "pending";
const PARTIAL: &str = "partial";
/// Com milissegundos: duas trocas no mesmo segundo não disputam o nome.
const STAMP: &str = "%Y%m%dT%H%M%S%3fZ";
/// A versão anterior de um banco de antes desta marca.
const UNKNOWN: &str = "unknown";

/// Um daemon está copiando este banco: o app desktop, que é outro processo, avisa o que a abertura está esperando. Quem conta é a parcial.
pub fn copying(db: &Path) -> bool {
    partials(&folder(db)).next().is_some()
}

/// `AV_DB_BACKUP`: `0`, `false`, `off` ou `no` desligam a cópia.
pub fn enabled() -> bool {
    enabled_from(std::env::var("AV_DB_BACKUP").ok().as_deref())
}

fn enabled_from(var: Option<&str>) -> bool {
    !matches!(var.map(|v| v.trim().to_ascii_lowercase()).as_deref(), Some("0" | "false" | "off" | "no"))
}

/// Copia o banco se quem o abriu por último foi outra versão, ou se as mensagens dele ainda vão ser convertidas: um build da mesma versão
/// também converte. Um banco novo não tem o que copiar.
pub(super) fn before_migrations(conn: &Connection, db: &Path, version: &str) -> anyhow::Result<()> {
    let is_new: bool = conn.query_row("SELECT NOT EXISTS (SELECT 1 FROM sqlite_master)", [], |r| r.get(0))?;
    if is_new {
        return Ok(());
    }
    let previous = match has_table(conn, "settings")? {
        true => conn.query_row("SELECT data FROM settings WHERE key = ?1", [VERSION_KEY], |r| r.get::<_, String>(0)).optional()?,
        false => None,
    };
    if previous.as_deref() == Some(version) && !message_format::pending(conn)? {
        return Ok(());
    }
    let previous = previous.unwrap_or_else(|| UNKNOWN.to_owned());
    copy(conn, db, &previous, version).with_context(|| {
        format!(
            "não deu para copiar o banco antes de passar da versão {previous} para a {version}; ele ficou como estava. \
             Libere espaço ou confira a permissão de {}. Para seguir sem a cópia, suba uma vez com AV_DB_BACKUP=0",
            folder(db).display()
        )
    })
}

/// As migrações acabaram: guarda a versão que abriu o banco.
pub(super) fn opened(conn: &Connection, db: &Path, version: &str) -> anyhow::Result<()> {
    conn.execute(
        "INSERT INTO settings (key, data) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET data = excluded.data WHERE data <> excluded.data",
        [VERSION_KEY, version],
    )?;
    // Sem a pasta (nenhuma cópia ainda) não há o que apagar. O banco já migrou: uma falha aqui não o impede de abrir.
    let dir = folder(db);
    // Quem voltou à versão anterior depois de uma cópia interrompida não copia de novo, e ela contaria como em andamento.
    clear_partials(&dir);
    let pending = dir.join(PENDING);
    if pending.exists()
        && let Err(e) = std::fs::remove_file(&pending)
    {
        tracing::warn!("não deu para apagar {}: {e}", pending.display());
    }
    Ok(())
}

fn folder(db: &Path) -> PathBuf {
    let mut name = db.as_os_str().to_owned();
    name.push(".copies");
    name.into()
}

fn copy(conn: &Connection, db: &Path, previous: &str, version: &str) -> anyhow::Result<()> {
    let dir = folder(db);
    create_private_dir(&dir)?;
    clear_partials(&dir);
    let pending = dir.join(PENDING);
    let change = format!("{previous}\n{version}\n");
    if let Ok(text) = std::fs::read_to_string(&pending)
        && let Some(name) = text.strip_prefix(&change)
        && stamp(name).is_some()
        && dir.join(name).is_file()
    {
        tracing::info!("a cópia do banco para a versão {version} já existe: {}", dir.join(name).display());
        return Ok(());
    }

    let start = std::time::Instant::now();
    // A versão vem do banco: só o que cabe num nome de arquivo.
    let label: String = previous.chars().map(|c| if c.is_ascii_alphanumeric() || ".-+".contains(c) { c } else { '-' }).take(64).collect();
    let name = format!("{label}_{}.db", Utc::now().format(STAMP));
    // Some se algo der errado no meio.
    let partial = tempfile::Builder::new().prefix(PARTIAL).tempfile_in(&dir)?;
    {
        let mut target = Connection::open(partial.path())?;
        // Um arquivo descartável até o `rename`: o journal só gravaria tudo duas vezes.
        target.execute_batch("PRAGMA journal_mode = OFF; PRAGMA synchronous = OFF;")?;
        let backup = rusqlite::backup::Backup::new(conn, &mut target)?;
        match backup.step(-1)? {
            rusqlite::backup::StepResult::Done => {}
            other => anyhow::bail!("a cópia parou no meio ({other:?})"),
        }
    }
    partial.as_file().set_permissions(std::fs::metadata(db)?.permissions())?;
    partial.as_file().sync_all()?;
    let target = dir.join(&name);
    partial.persist_noclobber(&target)?;
    std::fs::write(&pending, format!("{change}{name}"))?;
    #[cfg(unix)]
    std::fs::File::open(&dir)?.sync_all()?;
    tracing::info!("banco copiado em {} ms antes de passar da versão {previous} para a {version}: {}", start.elapsed().as_millis(), target.display());
    // Sobra não impede nada: a próxima troca tenta de novo.
    if let Err(e) = rotate(&dir) {
        tracing::warn!("não deu para apagar as cópias antigas do banco: {e}");
    }
    Ok(())
}

/// Apaga o que sobrou de cópias interrompidas (um `kill`, a queda da máquina). A trava do banco já é deste processo:
/// nenhuma está em andamento.
fn clear_partials(dir: &Path) {
    for partial in partials(dir) {
        if let Err(e) = std::fs::remove_file(&partial) {
            tracing::warn!("não deu para apagar a cópia interrompida {}: {e}", partial.display());
        }
    }
}

/// Pelo nome que o `tempfile` dá: o prefixo e 6 letras ou números.
fn partials(dir: &Path) -> impl Iterator<Item = PathBuf> {
    let ours = |name: &str| name.strip_prefix(PARTIAL).is_some_and(|n| n.len() == 6 && n.bytes().all(|b| b.is_ascii_alphanumeric()));
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(move |entry| entry.file_name().to_str().is_some_and(ours) && entry.file_type().is_ok_and(|t| t.is_file()))
        .map(|entry| entry.path())
}

/// Só o dono entra, qualquer que seja o modo do banco: a cópia tem as mesmas conversas.
fn create_private_dir(dir: &Path) -> std::io::Result<()> {
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(dir)
}

/// A data no nome de uma cópia; `None` se o arquivo não é uma.
fn stamp(name: &str) -> Option<NaiveDateTime> {
    let (version, stamp) = name.strip_suffix(".db")?.rsplit_once('_')?;
    if version.is_empty() || version.contains(['/', '\\']) {
        return None;
    }
    NaiveDateTime::parse_from_str(stamp, STAMP).ok()
}

fn rotate(dir: &Path) -> std::io::Result<()> {
    let mut copies = Vec::new();
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry.file_name();
        if let Some(at) = name.to_str().and_then(stamp).filter(|_| entry.file_type().is_ok_and(|t| t.is_file())) {
            copies.push((at, entry.path()));
        }
    }
    copies.sort();
    copies.reverse();
    for (_, path) in copies.into_iter().skip(KEEP) {
        std::fs::remove_file(path)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Store;

    fn copies(db: &Path) -> Vec<String> {
        let Ok(dir) = std::fs::read_dir(folder(db)) else { return Vec::new() };
        let mut names: Vec<_> = dir.map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        names.sort();
        names
    }

    fn setting(db: &Path, key: &str) -> Option<String> {
        let conn = Connection::open_with_flags(db, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        conn.query_row("SELECT data FROM settings WHERE key = ?1", [key], |r| r.get(0)).optional().unwrap()
    }

    fn scene() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("agent-vision.db");
        (dir, db)
    }

    #[test]
    fn copia_so_quando_a_versao_muda() {
        let (_dir, db) = scene();
        Store::open_as(&db, "1.0.0", true).unwrap().set_setting("quem", "\"antes\"").unwrap();
        assert!(copies(&db).is_empty(), "banco novo não gera cópia");
        drop(Store::open_as(&db, "1.0.0", true).unwrap());
        assert!(copies(&db).is_empty(), "a mesma versão não gera cópia");

        let store = Store::open_as(&db, "1.0.1-beta.2", true).unwrap();
        store.set_setting("quem", "\"depois\"").unwrap();
        let names = copies(&db);
        assert_eq!(names.len(), 1, "{names:?}");
        assert!(names[0].starts_with("1.0.0_"), "{names:?}");
        let copy = folder(&db).join(&names[0]);
        assert_eq!(setting(&copy, "quem").as_deref(), Some("\"antes\""));
        assert_eq!(setting(&copy, VERSION_KEY).as_deref(), Some("1.0.0"));
        drop(store);
        // Voltar para uma versão mais antiga também é trocar.
        drop(Store::open_as(&db, "1.0.0", true).unwrap());
        assert!(copies(&db).iter().any(|n| n.starts_with("1.0.1-beta.2_")));
    }

    #[test]
    fn mensagens_a_converter_pedem_copia_na_mesma_versao() {
        let (_dir, db) = scene();
        let old = |db: &Path| {
            drop(Store::open_as(db, "1.0.0", true).unwrap());
            let data = serde_json::json!({ "id": uuid::Uuid::nil(), "agent": "codex", "prompt": "veja\n\n[Tela atual: Início (/)]", "cwd": "/p", "status": "completed", "created_at": "2026-01-01T00:00:00Z" });
            let conn = Connection::open(db).unwrap();
            conn.execute("INSERT INTO tasks (id, status, created_at, data) VALUES (?1, 'completed', '2026-01-01T00:00:00Z', ?2)", [uuid::Uuid::nil().to_string(), data.to_string()]).unwrap();
            conn.execute("DELETE FROM settings WHERE key = ?1", [message_format::DONE]).unwrap();
        };
        let prompt = |db: &Path| Connection::open(db).unwrap().query_row("SELECT json_extract(data,'$.prompt') FROM tasks", [], |r| r.get::<_, String>(0)).unwrap();
        old(&db);
        drop(Store::open_as(&db, "1.0.0", true).unwrap());
        let names = copies(&db);
        assert_eq!(names.len(), 1, "{names:?}");
        assert!(prompt(&folder(&db).join(&names[0])).contains("[Tela atual: ") && prompt(&db) == "veja");
        drop(Store::open_as(&db, "1.0.0", true).unwrap());
        assert_eq!(copies(&db).len(), 1, "convertido, não copia de novo");
        // Com a cópia desligada, converte sem ela.
        let (_dir, db) = scene();
        old(&db);
        drop(Store::open_as(&db, "1.0.0", false).unwrap());
        assert!(copies(&db).is_empty() && prompt(&db) == "veja");
    }

    #[test]
    fn a_copia_leva_o_que_ainda_esta_no_wal_e_abre_sozinha() {
        let (dir, db) = scene();
        drop(Store::open_as(&db, "1.0.0", true).unwrap());
        // Um processo que morreu: o dado só está no WAL, e o arquivo principal não o tem.
        let crashed = dir.path().join("caiu.db");
        {
            let conn = Connection::open(&db).unwrap();
            conn.execute_batch("PRAGMA wal_autocheckpoint = 0; INSERT INTO settings (key, data) VALUES ('no_wal', '1');").unwrap();
            for suffix in ["", "-wal"] {
                let path = |base: &Path| PathBuf::from(format!("{}{suffix}", base.display()));
                std::fs::copy(path(&db), path(&crashed)).unwrap();
            }
        }
        assert!(std::fs::metadata(format!("{}-wal", crashed.display())).unwrap().len() > 0);
        drop(Store::open_as(&crashed, "2.0.0", true).unwrap());
        let copy = folder(&crashed).join(&copies(&crashed)[0]);
        assert_eq!(setting(&copy, "no_wal").as_deref(), Some("1"));
        let conn = Connection::open(&copy).unwrap();
        assert_eq!(conn.query_row("PRAGMA integrity_check", [], |r| r.get::<_, String>(0)).unwrap(), "ok");
    }

    #[test]
    fn banco_de_antes_da_marca_ganha_copia() {
        let (_dir, db) = scene();
        Connection::open(&db).unwrap().execute_batch("CREATE TABLE tasks (id TEXT PRIMARY KEY, status TEXT NOT NULL, created_at TEXT NOT NULL, data TEXT NOT NULL);").unwrap();
        drop(Store::open_as(&db, "1.0.0", true).unwrap());
        assert!(copies(&db)[0].starts_with("unknown_"));
        assert_eq!(setting(&db, VERSION_KEY).as_deref(), Some("1.0.0"));
    }

    #[test]
    fn ficam_as_tres_mais_novas_e_nada_alem_delas_e_apagado() {
        let (dir, db) = scene();
        drop(Store::open_as(&db, "1.0.0", true).unwrap());
        let mine = dir.path().join("backup-antes");
        std::fs::create_dir(&mine).unwrap();
        create_private_dir(&folder(&db)).unwrap();
        let other = folder(&db).join("minha-copia.db");
        std::fs::write(&other, "x").unwrap();
        for minor in 1..=5 {
            drop(Store::open_as(&db, &format!("1.{minor}.0"), true).unwrap());
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        let names: Vec<_> = copies(&db).into_iter().filter(|n| stamp(n).is_some()).collect();
        let versions: Vec<_> = names.iter().map(|n| n.split('_').next().unwrap()).collect();
        assert_eq!(versions, ["1.2.0", "1.3.0", "1.4.0"]);
        assert!(other.exists() && mine.exists());
        assert_eq!(copies(&db).len(), 4, "nem parcial nem marca sobram: {:?}", copies(&db));
    }

    #[test]
    fn a_parcial_diz_que_ha_uma_copia_e_a_interrompida_sai_na_proxima_abertura() {
        let (_dir, db) = scene();
        drop(Store::open_as(&db, "1.0.0", true).unwrap());
        let dir = folder(&db);
        create_private_dir(&dir).unwrap();
        let other = dir.join("partial-minha.db");
        std::fs::write(&other, "x").unwrap();
        assert!(!copying(&db));
        // Na troca, que copia de novo, e em quem voltou à versão de antes, que não copia.
        for version in ["2.0.0", "2.0.0"] {
            // O daemon morto no meio da cópia não roda a limpeza do `tempfile`.
            let (_, left) = tempfile::Builder::new().prefix(PARTIAL).tempfile_in(&dir).unwrap().keep().unwrap();
            assert!(copying(&db));
            drop(Store::open_as(&db, version, true).unwrap());
            assert!(!left.exists() && other.exists() && !copying(&db));
        }
        assert!(copies(&db).iter().any(|n| n.starts_with("1.0.0_")));
    }

    #[test]
    fn sem_a_copia_o_banco_nao_abre_e_fica_como_estava() {
        let (_dir, db) = scene();
        Store::open_as(&db, "1.0.0", true).unwrap().set_setting("quem", "\"antes\"").unwrap();
        // No lugar da pasta há um arquivo: a cópia não tem onde ficar.
        std::fs::write(folder(&db), "x").unwrap();
        let before = std::fs::read(&db).unwrap();
        let error = format!("{:#}", Store::open_as(&db, "2.0.0", true).err().expect("não abre"));
        assert!(error.contains("AV_DB_BACKUP=0") && error.contains("1.0.0") && error.contains("2.0.0"), "{error}");
        assert_eq!(std::fs::read(&db).unwrap(), before);
        assert_eq!(setting(&db, VERSION_KEY).as_deref(), Some("1.0.0"));
        // A versão anterior segue abrindo.
        drop(Store::open_as(&db, "1.0.0", true).unwrap());
    }

    #[test]
    fn copia_que_falha_no_meio_nao_deixa_resto() {
        let (_dir, db) = scene();
        drop(Store::open_as(&db, "1.0.0", true).unwrap());
        // Uma transação de escrita de outra conexão segura o banco: a cópia começa e não termina.
        let conn = Connection::open(&db).unwrap();
        conn.execute_batch("PRAGMA locking_mode = EXCLUSIVE; BEGIN EXCLUSIVE; CREATE TABLE x (y);").unwrap();
        let source = Connection::open_with_flags(&db, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        source.busy_timeout(std::time::Duration::ZERO).unwrap();
        assert!(copy(&source, &db, "1.0.0", "2.0.0").is_err());
        assert!(copies(&db).is_empty(), "{:?}", copies(&db));
    }

    #[test]
    fn religar_depois_de_uma_migracao_que_falhou_nao_refaz_a_copia() {
        let (_dir, db) = scene();
        drop(Store::open_as(&db, "1.0.0", true).unwrap());
        // As tentativas que copiam e morrem antes do fim das migrações.
        for _ in 0..5 {
            before_migrations(&Connection::open(&db).unwrap(), &db, "2.0.0").unwrap();
        }
        assert_eq!(copies(&db).iter().filter(|n| stamp(n).is_some()).count(), 1);
        // Outro destino é outra troca.
        before_migrations(&Connection::open(&db).unwrap(), &db, "2.0.1").unwrap();
        assert_eq!(copies(&db).iter().filter(|n| stamp(n).is_some()).count(), 2);
        drop(Store::open_as(&db, "2.0.1", true).unwrap());
        assert!(!folder(&db).join(PENDING).exists());
    }

    #[test]
    fn desligada_abre_sem_copiar_e_guarda_a_versao() {
        let (_dir, db) = scene();
        drop(Store::open_as(&db, "1.0.0", true).unwrap());
        drop(Store::open_as(&db, "2.0.0", false).unwrap());
        assert!(copies(&db).is_empty());
        assert_eq!(setting(&db, VERSION_KEY).as_deref(), Some("2.0.0"));
        assert!(enabled_from(None) && enabled_from(Some("")) && enabled_from(Some("1")));
        assert!(!enabled_from(Some("0")) && !enabled_from(Some(" Off ")));
    }

    #[cfg(unix)]
    #[test]
    fn a_copia_tem_o_modo_do_banco_numa_pasta_so_do_dono() {
        use std::os::unix::fs::PermissionsExt;
        let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
        for wanted in [0o600, 0o640] {
            let (_dir, db) = scene();
            drop(Store::open_as(&db, "1.0.0", true).unwrap());
            std::fs::set_permissions(&db, std::fs::Permissions::from_mode(wanted)).unwrap();
            drop(Store::open_as(&db, "2.0.0", true).unwrap());
            assert_eq!(mode(&folder(&db).join(&copies(&db)[0])), wanted);
            assert_eq!(mode(&folder(&db)), 0o700);
        }
    }
}
