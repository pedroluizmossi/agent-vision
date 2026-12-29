//! Embute apenas os arquivos explicitamente enumerados no catálogo oficial, comprimidos em gzip no `OUT_DIR`.
//! A compilação normal não exige Python, rede nem a execução de plugins.
use flate2::{Compression, write::GzEncoder};
use sha2::{Digest, Sha256};
use std::{env, fs, io::Write, path::PathBuf};

fn main() {
    let root = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap()).join("../../plugins");
    let out_dir = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let gz_dir = out_dir.join("catalog-gz");
    fs::create_dir_all(&gz_dir).unwrap();
    let file = root.join("catalog.json");
    println!("cargo:rerun-if-changed={}", file.display());
    let catalog: serde_json::Value = serde_json::from_slice(&fs::read(file).unwrap()).unwrap();
    assert_eq!(catalog["version"], 1);
    let mut code = String::from("&[\n");
    let mut idx = 0usize;
    for plugin in catalog["plugins"].as_array().unwrap() {
        let id = plugin["id"].as_str().unwrap();
        for entry in plugin["files"].as_array().unwrap() {
            let name = entry["path"].as_str().unwrap();
            let mut path = root.clone();
            for part in std::iter::once(id).chain(name.split('/')) {
                assert!(
                    !part.is_empty()
                        && !part.starts_with('.')
                        && part
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
                );
                path.push(part);
                assert!(!path.is_symlink());
            }
            assert!(path.is_file());
            println!("cargo:rerun-if-changed={}", path.display());
            let raw = fs::read(&path).unwrap();
            let hash = Sha256::digest(&raw)
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<String>();
            assert_eq!(
                entry["sha256"], hash,
                "atualize o catálogo com python3 scripts/plugin-catalog.py"
            );
            let mut encoder = GzEncoder::new(Vec::new(), Compression::best());
            encoder.write_all(&raw).unwrap();
            let compressed = encoder.finish().unwrap();
            let gz_path = gz_dir.join(format!("{idx}.gz"));
            idx += 1;
            fs::write(&gz_path, compressed).unwrap();
            let executable = entry["executable"].as_bool().unwrap();
            code.push_str(&format!(
                "({id:?}, {name:?}, include_bytes!({gz_path:?}), {executable}),\n"
            ));
        }
    }
    code.push(']');
    fs::write(out_dir.join("catalog.rs"), code).unwrap();
}
