//! Rust: a suíte de testes, a pasta de build e os comandos do Cargo. Não sugere serviços: nada no `Cargo.toml` diz qual binário é um
//! servidor. Porta, log e stack trace ficam sem resposta até alguém conferir os formatos.
//!
//! O `id` é `cargo`, e não `rust`: é o nome da suíte que os projetos dos usuários já guardam.

use super::{
    BuildDir, DevCommand, DevCommands, LanguageProfile, Mark, ProjectFiles, ServiceSuggestion, SourceQuery,
    StackFramePattern, SuggestContext,
};

pub struct RustProfile;

const CARGO: &[&str] = &["cargo"];

impl LanguageProfile for RustProfile {
    fn id(&self) -> &'static str {
        "cargo"
    }

    fn label(&self) -> &'static str {
        "Rust"
    }

    fn manifests(&self) -> &'static [&'static str] {
        &["Cargo.toml"]
    }

    fn suggest(&self, _files: &ProjectFiles, _ctx: &SuggestContext) -> Vec<ServiceSuggestion> {
        Vec::new()
    }

    fn stack_frame(&self) -> Option<StackFramePattern> {
        None
    }

    fn log_lines(&self) -> &'static [&'static str] {
        &[]
    }

    fn source_path(&self, _symbol: &str, _file: &str) -> Option<SourceQuery> {
        None
    }

    fn test_suite(&self) -> Option<(&'static str, &'static [&'static str])> {
        Some(("cargo", &["test", "--locked"]))
    }

    /// O Cargo resume cada crate numa linha `test result:`. Num workspace, basta um ter rodado testes.
    fn no_tests(&self, output: &str) -> bool {
        let ran = output.lines().filter_map(|l| l.split_once("test result: ")).any(|(_, result)| {
            result.split([';', '.']).any(|part| {
                let count = part.trim().strip_suffix(" passed").or_else(|| part.trim().strip_suffix(" failed"));
                count.and_then(|n| n.parse::<u64>().ok()).is_some_and(|n| n > 0)
            })
        });
        !ran && output.lines().any(|l| l.trim() == "running 0 tests")
    }

    fn build_dirs(&self) -> &'static [BuildDir] {
        // O Cargo mexe em `target/<perfil>` a cada build: dois níveis bastam, e a pasta inteira tem centenas de milhares de arquivos.
        &[BuildDir { dir: "target", inside: Mark::File("CACHEDIR.TAG"), beside: "Cargo.toml", depth: 2 }]
    }

    fn generated_dirs(&self) -> &'static [&'static str] {
        &["target"]
    }

    fn dev_commands(&self) -> DevCommands {
        DevCommands {
            test: &[DevCommand { programs: CARGO, args: &["test"] }, DevCommand { programs: CARGO, args: &["nextest"] }],
            // `cargo run build`: o binário de tarefas do projeto (`xtask`).
            build: &[DevCommand { programs: CARGO, args: &["build"] }, DevCommand { programs: CARGO, args: &["run", "build"] }],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EMPTY: &str = "\nrunning 0 tests\n\ntest result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s\n";

    #[test]
    fn so_o_workspace_sem_nenhum_teste_nao_vale_como_prova() {
        let passed = "\nrunning 2 tests\ntest tests::a ... ok\ntest tests::b ... ok\n\ntest result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s\n";
        let ignored = "\nrunning 1 test\ntest tests::lento ... ignored\n\ntest result: ok. 0 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out; finished in 0.00s\n";
        let failed = "\nrunning 1 test\ntest tests::a ... FAILED\n\ntest result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s\n";
        let empty = |parts: &[&str]| RustProfile.no_tests(&parts.concat());
        assert!(empty(&[EMPTY, EMPTY]));
        assert!(empty(&[ignored, EMPTY]), "só ignorados, e os doctests vazios");
        assert!(!empty(&[EMPTY, passed, EMPTY]), "um crate com testes basta");
        assert!(!empty(&[EMPTY, failed]), "o que falhou rodou");
        assert!(!empty(&["error: could not compile `app`"]));
    }
}
