//! Instalação local a partir do catálogo compilado. Nunca recebe URL, caminho
//! ou bytes do cliente. A aprovação de execução continua sendo uma operação separada.
use super::{PluginError, dev::Staging, manifest};
use std::path::Path;

type Entry = (&'static str, &'static str, &'static [u8], bool);
const FILES: &[Entry] = include!(concat!(env!("OUT_DIR"), "/catalog.rs"));

pub fn list() -> serde_json::Value {
    let mut catalog: serde_json::Value =
        serde_json::from_str(include_str!("../../../../plugins/catalog.json")).unwrap();
    for entry in catalog["plugins"].as_array_mut().unwrap() {
        entry.as_object_mut().unwrap().remove("files");
    }
    catalog
}

pub fn stage(dir: &Path, id: &str) -> Result<Staging, PluginError> {
    if !manifest::valid_id(id) || !FILES.iter().any(|f| f.0 == id) {
        return Err(PluginError::NotFound(id.into()));
    }
    // Falha de disco na área temporária é do daemon (500), não do pedido.
    prepare(dir, id, FILES).map_err(PluginError::Io)
}

fn prepare(dir: &Path, id: &str, files: &[Entry]) -> Result<Staging, String> {
    let staging = Staging::new(dir, "av-official")?;
    let root = staging.root.join(id);
    for &(_, name, bytes, executable) in files.iter().filter(|f| f.0 == id) {
        let path = root.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).map_err(|e| e.to_string())?;
        std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
        #[cfg(unix)]
        if executable {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))
                .map_err(|e| e.to_string())?;
        }
        #[cfg(not(unix))]
        let _ = executable;
    }
    Ok(staging)
}

#[test]
fn separa_arquivos_por_id_e_descarta_area_temporaria() {
    let tmp = tempfile::tempdir().unwrap();
    let stage = prepare(
        tmp.path(),
        "aa",
        &[("aa", "bin/a", b"a", true), ("bb", "b", b"b", false)],
    )
    .unwrap();
    let root = stage.root.clone();
    assert_eq!(std::fs::read(root.join("aa/bin/a")).unwrap(), b"a");
    assert!(!root.join("aa/b").exists());
    drop(stage);
    assert!(!root.exists());
    assert!(super::catalog::stage(tmp.path(), "../a").is_err());
}

/// As pontes do daemon só atendem pacotes idênticos aos embutidos, inclusive os modos.
/// Os dois pacotes são planos (sem subpastas).
pub(crate) fn integration(id: &str, digest: Option<&str>) -> bool {
    use sha2::{Digest, Sha256};
    if !matches!(id, "ai-memory" | "code-index") || digest.is_none() {
        return false;
    }
    let mut files: Vec<_> = FILES.iter().filter(|f| f.0 == id).collect();
    files.sort_by_key(|f| f.1);
    let mut hash = Sha256::new();
    for &(_, path, bytes, executable) in files {
        let mut payload = vec![u8::from(executable)];
        payload.extend_from_slice(&Sha256::digest(bytes));
        super::digest::record(&mut hash, b'F', path, &payload);
    }
    let hex: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
    digest == Some(format!("sha256:{hex}").as_str())
}
