//! No Windows, compila o lançador (`src/launcher.rs`), que vira o `.exe` de cada programa falso. Só a
//! biblioteca padrão e o `rustc` que o cargo usa: nenhum crate a mais, nada no código de produção.

use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=src/launcher.rs");
    if std::env::var_os("CARGO_CFG_WINDOWS").is_none() {
        return;
    }
    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR")).join("av-fake-cli-launcher.exe");
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    let target = std::env::var("TARGET").expect("TARGET");
    let status = Command::new(rustc)
        .args(["--edition", "2021", "--crate-type", "bin", "--crate-name", "av_fake_cli_launcher"])
        .args(["-C", "opt-level=1", "--target", &target, "-o"])
        .arg(&out)
        .arg("src/launcher.rs")
        .status()
        .expect("abrir o rustc para compilar o lançador");
    assert!(status.success(), "o lançador da CLI falsa não compilou");
    println!("cargo:rustc-env=FAKE_CLI_LAUNCHER={}", out.display());
}
