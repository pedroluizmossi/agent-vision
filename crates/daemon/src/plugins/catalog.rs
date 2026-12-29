//! Instalação local a partir do catálogo compilado. Nunca recebe URL, caminho
//! ou bytes do cliente. A aprovação de execução continua sendo uma operação separada.
use super::{PluginError, dev::Staging, manifest};
use flate2::read::GzDecoder;
use std::io::Read;
use std::path::Path;

type Entry = (&'static str, &'static str, &'static [u8], bool);
const FILES: &[Entry] = include!(concat!(env!("OUT_DIR"), "/catalog.rs"));

fn gunzip(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    GzDecoder::new(bytes).read_to_end(&mut out).map_err(|e| e.to_string())?;
    Ok(out)
}

pub fn list() -> serde_json::Value {
    let mut catalog = CATALOG.clone();
    catalog.as_object_mut().unwrap().remove("retired");
    for entry in catalog["plugins"].as_array_mut().unwrap() {
        let entry = entry.as_object_mut().unwrap();
        entry.remove("files");
        entry.remove("previous");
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
        let raw = if bytes.starts_with(&[0x1f, 0x8b]) { gunzip(bytes)? } else { bytes.to_vec() };
        std::fs::write(&path, raw).map_err(|e| e.to_string())?;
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

/// Os ids do catálogo.
pub(crate) fn ids() -> Vec<&'static str> {
    let mut ids: Vec<_> = FILES.iter().map(|f| f.0).collect();
    ids.dedup();
    ids
}

static CATALOG: std::sync::LazyLock<serde_json::Value> =
    std::sync::LazyLock::new(|| serde_json::from_str(include_str!("../../../../plugins/catalog.json")).unwrap());

/// O conteúdo é o de um pacote que uma versão anterior do app instalava (`previous` do catálogo, ou `retired`).
pub(crate) fn was_official(id: &str, digest: &str) -> bool {
    let plugins = CATALOG["plugins"].as_array().into_iter().flatten();
    let previous = plugins.filter(|p| p["id"] == id).flat_map(|p| p["previous"].as_array().into_iter().flatten());
    previous.chain(CATALOG["retired"][id].as_array().into_iter().flatten()).any(|d| d == digest)
}

/// O resumo do pacote que este app traz, igual ao da pasta instalada ([`super::digest`]).
#[cfg(test)]
pub(crate) fn digest(id: &str) -> Option<String> {
    use sha2::{Digest, Sha256};
    // Na ordem de uma varredura: cada pasta antes do que tem dentro.
    let mut entries = std::collections::BTreeMap::<Vec<&str>, Option<(&[u8], bool)>>::new();
    for &(_, path, bytes, executable) in FILES.iter().filter(|f| f.0 == id) {
        let parts: Vec<&str> = path.split('/').collect();
        for depth in 1..parts.len() {
            entries.insert(parts[..depth].to_vec(), None);
        }
        entries.insert(parts, Some((bytes, executable)));
    }
    if entries.is_empty() {
        return None;
    }
    let mut hash = Sha256::new();
    for (path, file) in entries {
        let mut payload = Vec::new();
        if let Some((bytes, executable)) = file {
            // Fora do Unix a pasta não guarda o bit de execução.
            let raw = if bytes.starts_with(&[0x1f, 0x8b]) { gunzip(bytes).unwrap() } else { bytes.to_vec() };
            payload.push(u8::from(executable && cfg!(unix)));
            payload.extend_from_slice(&Sha256::digest(&raw));
        }
        super::digest::record(&mut hash, if file.is_some() { b'F' } else { b'D' }, &path.join("/"), &payload);
    }
    let hex: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
    Some(format!("sha256:{hex}"))
}
