//! Confere e regera `app/src/bindings/core.ts` (ADR 0003). Só existe nos testes.
//!
//! Cada tipo com `#[ts(export)]` ganha do ts-rs um teste `export_bindings_*`, que grava no
//! `TS_RS_EXPORT_DIR` só os tipos daquela execução. Por isso o `.cargo/config.toml` aponta esse diretório
//! para `target/`, que ninguém lê, e **nenhum teste de exportação escreve no app**. O conteúdo de verdade
//! sai daqui: o próprio binário de testes roda de novo, com todos os `export_bindings_*` e num diretório
//! temporário novo. Não há cargo no meio (nada recompila nem espera trava), sobra de rodada anterior
//! nem lista de tipos para manter.
//!
//! `cargo test` só compara; `cargo bindings` (apelido no `.cargo/config.toml`) grava.

use std::path::Path;
use std::process::{Command, Stdio};

const ARQUIVO: &str = "core.ts";
/// Só o `cargo bindings` define.
const GRAVAR: &str = "CORE_TS_UPDATE";

/// Todos os tipos exportados por este binário, numa exportação nova e completa.
fn exportacao_completa() -> String {
    let dir = tempfile::tempdir().unwrap();
    let saida = Command::new(std::env::current_exe().unwrap())
        // O nome deste teste não pode casar com o filtro, ou o filho chamaria a si mesmo.
        .args(["export_bindings_", "--test-threads=1"])
        .env("TS_RS_EXPORT_DIR", dir.path())
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(
        saida.status.success(),
        "a exportação dos tipos falhou:\n{}{}",
        String::from_utf8_lossy(&saida.stdout),
        String::from_utf8_lossy(&saida.stderr)
    );
    let arquivos: Vec<_> = std::fs::read_dir(dir.path()).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert_eq!(arquivos, [ARQUIVO], "todo tipo exportado leva `#[ts(export, export_to = \"{ARQUIVO}\")]`");
    std::fs::read_to_string(dir.path().join(ARQUIVO)).unwrap()
}

/// Troca o arquivo de uma vez: quem lê vê o conteúdo antigo inteiro ou o novo inteiro.
fn gravar(destino: &Path, conteudo: &str) {
    let temporario = destino.with_file_name(format!(".{ARQUIVO}.{}.tmp", std::process::id()));
    let resultado = std::fs::write(&temporario, conteudo).and_then(|()| std::fs::rename(&temporario, destino));
    if resultado.is_err() {
        let _ = std::fs::remove_file(&temporario);
    }
    resultado.unwrap();
}

#[test]
fn core_ts_em_dia() {
    // Lido na execução, e não com `env!`: com o `CARGO_TARGET_DIR` compartilhado entre worktrees, o
    // caminho compilado poderia ser o de outra.
    let crate_dir = std::env::var_os("CARGO_MANIFEST_DIR").expect("rode pelo cargo");
    let destino = Path::new(&crate_dir).join("../../app/src/bindings").join(ARQUIVO);
    let gerado = exportacao_completa();
    // Sem CRLF: num checkout antigo do Windows (de antes do `eol=lf` do `.gitattributes`) só o fim de linha difere.
    let atual = std::fs::read_to_string(&destino).unwrap_or_default().replace("\r\n", "\n");
    if gerado == atual {
        return;
    }
    if std::env::var_os(GRAVAR).is_some() {
        gravar(&destino, &gerado);
        return;
    }
    let linha = gerado.lines().zip(atual.lines()).take_while(|(g, a)| g == a).count();
    panic!(
        "app/src/bindings/{ARQUIVO} está desatualizado (primeira diferença na linha {}).\n  gerado: {:?}\n  atual:  {:?}\nRode `cargo bindings` e commite o arquivo.",
        linha + 1,
        gerado.lines().nth(linha),
        atual.lines().nth(linha),
    );
}
