//! Pilha da thread principal do `av` no Windows.
//!
//! O Windows dá 1 MiB à thread principal (o Linux dá 8 MiB). Em debug, o futuro do `main` com o
//! `serve` do daemon e a montagem do roteador não cabem nisso e o `av daemon` cai com
//! `STATUS_STACK_OVERFLOW` logo ao subir. O link pede os mesmos 8 MiB do Linux. Fica no `build.rs`,
//! e não em `.cargo/config.toml`, porque a variável `RUSTFLAGS` (o CI usa) substitui os `rustflags`
//! da config.

const STACK_BYTES: u64 = 8 * 1024 * 1024;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    match std::env::var("CARGO_CFG_TARGET_ENV").as_deref() {
        Ok("msvc") => println!("cargo:rustc-link-arg-bins=/STACK:{STACK_BYTES}"),
        Ok("gnu") => println!("cargo:rustc-link-arg-bins=-Wl,--stack,{STACK_BYTES}"),
        _ => {}
    }
}
