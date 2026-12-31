//! Embute a documentação que o usuário lê (`docs/`, menos `contribuir/`) para as ferramentas do guia (`src/guide.rs`).
//!
//! Embutida, a resposta do assistente é sempre a da versão que está rodando, sem rede e sem o repositório por perto.

use std::path::{Path, PathBuf};
use std::{env, fs};

const FOLDERS: &[&str] = &["comecar", "conceitos", "guias", "referencia"];

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let docs = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR")).join("../../docs");
    let mut files = Vec::new();
    for folder in FOLDERS {
        let dir = docs.join(folder);
        println!("cargo:rerun-if-changed={}", dir.display());
        collect(&dir, &mut files);
    }
    files.sort();
    let mut out = String::from("&[\n");
    for file in &files {
        let name = file.strip_prefix(&docs).expect("dentro de docs").to_string_lossy().replace('\\', "/");
        out.push_str(&format!("    ({name:?}, include_str!({:?})),\n", file.display().to_string()));
    }
    out.push(']');
    let target = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR")).join("guide_pages.rs");
    fs::write(target, out).expect("gravar guide_pages.rs");
}

fn collect(dir: &Path, files: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).unwrap_or_else(|e| panic!("ler {}: {e}", dir.display())).flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect(&path, files);
        } else if path.extension().is_some_and(|e| e == "md") {
            files.push(path);
        }
    }
}
