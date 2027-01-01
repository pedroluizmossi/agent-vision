//! Gera e confere `docs/referencia/suporte-por-linguagem.md` (ADR 0123): o que cada perfil atende. Só existe nos testes.
//!
//! - **O "não" sai do perfil** ([`works`]): a tabela não tem como prometer o que o código não faz. Onde a resposta depende de uma
//!   entrada (sugerir serviços, ler a saída da suíte), ela vem de um exemplo.
//! - **À mão, só o motivo** ([`gap`]): o que falta num "não" ou num "parcial". Com o perfil atendendo, um motivo vira "parcial".
//! - Para regerar: `UPDATE_REFERENCE_DOCS=1 cargo test -p av-core suporte_em_dia`.

use std::path::Path;

use super::{LanguageProfile, PROFILES, profile, suggestions_posix};

const PAGE: &str = "docs/referencia/suporte-por-linguagem.md";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Use {
    Services,
    Port,
    StackTrace,
    LogFormat,
    Suite,
    NoTests,
    CleanBuild,
    LiveActivity,
}

/// Na ordem da página.
const USES: [(Use, &str); 8] = [
    (Use::Services, "Sugerir serviços"),
    (Use::Port, "Porta no log"),
    (Use::StackTrace, "Link no stack trace"),
    (Use::LogFormat, "Formato do log"),
    (Use::Suite, "Testes para verificar a entrega"),
    (Use::NoTests, "Perceber que nenhum teste rodou"),
    (Use::CleanBuild, "Limpar o build"),
    (Use::LiveActivity, "Reconhecer teste e build na atividade ao vivo"),
];

/// Quem responde por `id`: o outro perfil de Java, quando a função é dele e vale para os dois.
fn answers(id: &str, what: Use) -> &dyn LanguageProfile {
    let id = match (id, what) {
        ("java", Use::StackTrace) => "java-spring",
        ("java-spring", Use::Suite | Use::NoTests) => "java",
        _ => id,
    };
    profile(id).unwrap()
}

/// Um projeto pequeno com um servidor.
fn example(id: &str) -> &'static [(&'static str, &'static str)] {
    match id {
        "cargo" => &[("Cargo.toml", "[package]\nname = 'api'"), ("src/main.rs", "fn main() {}")],
        "java-spring" => &[("pom.xml", "<project><artifactId>api</artifactId><build><plugins><plugin><artifactId>spring-boot-maven-plugin</artifactId></plugin></plugins></build></project>")],
        "java" => &[
            ("pom.xml", "<project><artifactId>api</artifactId></project>"),
            ("src/main/java/a/Server.java", "package a; class Server { public static void main(String[] a) {} }"),
        ],
        "node" => &[("package.json", r#"{"scripts":{"dev":"vite"}}"#)],
        "python" => &[("pyproject.toml", "[project]\nname = 'api'"), ("main.py", "app = FastAPI()\n")],
        "go" => &[("go.mod", "module example.org/api"), ("main.go", "package main\nfunc main() {}")],
        _ => panic!("dê um projeto de exemplo ao perfil {id}"),
    }
}

/// A saída de uma suíte sem nenhum teste e a de uma que rodou.
fn outputs(id: &str) -> (&'static str, &'static str) {
    match id {
        "cargo" => ("running 0 tests", "running 0 tests\ntest result: ok. 2 passed; 0 failed; 0 ignored"),
        "java" => ("No tests to run.", "Tests run: 4, Failures: 0\nNo tests to run."),
        "node" => ("# tests 0", "# tests 3"),
        "python" => ("Ran 0 tests in 0.000s", "Ran 3 tests in 0.010s"),
        "go" => ("?   \ta\t[no test files]", "?   \ta\t[no test files]\nok  \tb\t0.01s"),
        _ => panic!("dê as saídas de exemplo da suíte {id}"),
    }
}

/// O código atende a função, pelo que o perfil responde.
fn works(id: &str, what: Use) -> bool {
    let p = answers(id, what);
    match what {
        Use::Services => {
            let dir = tempfile::tempdir().unwrap();
            for (file, text) in example(id) {
                let path = dir.path().join(file);
                std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                std::fs::write(path, text).unwrap();
            }
            suggestions_posix(dir.path()).iter().any(|s| s.profile == id)
        }
        Use::Port => !p.port_markers().is_empty(),
        Use::StackTrace => p.stack_frame().is_some(),
        Use::LogFormat => !p.log_lines().is_empty(),
        Use::Suite => p.test_suite().is_some(),
        Use::NoTests => {
            let (empty, ran) = outputs(p.id());
            p.no_tests(empty) && !p.no_tests(ran)
        }
        Use::CleanBuild => !p.build_dirs().is_empty(),
        Use::LiveActivity => !p.dev_commands().test.is_empty() || !p.dev_commands().build.is_empty(),
    }
}

/// O que falta para a função atender o perfil por inteiro; vazio, nada.
fn gap(id: &str, what: Use) -> &'static str {
    match (id, what) {
        ("cargo", Use::Services) => "Nada no `Cargo.toml` diz qual binário é um servidor.",
        ("cargo", Use::Port | Use::StackTrace) => "Nenhum formato foi conferido ainda.",
        ("cargo", Use::LogFormat) => "Nenhum formato foi conferido ainda. Vale só o realce comum a todas as linguagens, de data e nível.",
        ("java", Use::Services) => "No `cmd` do Windows, não sugere.",
        ("java", Use::Port) => "Um servidor Java genérico não anuncia a porta num formato conhecido.",
        ("java-spring", Use::Suite | Use::NoTests) => "Com Maven, pela suíte `java`. O Gradle não tem suíte.",
        ("java-spring", Use::CleanBuild) => "Só o `target` do Maven. O `build` do Gradle não tem uma marca que só ele grave, e o nome é comum em código do usuário.",
        ("node", Use::Port) => "Só quando o servidor anuncia a URL com `Local:` ou `Server listening at`.",
        ("node", Use::LogFormat) => "Vale só o realce comum a todas as linguagens, de data e nível.",
        ("node", Use::Suite) => "Só o `node --test`. Para Vitest, Jest e outros, use **Outro comando**.",
        ("node", Use::CleanBuild) => "O `node_modules` ocupa pouco e precisa de rede para voltar. `dist` e `build` não têm marca.",
        ("python", Use::Services) => "Só Django e ASGI (FastAPI e Starlette).",
        ("python", Use::LogFormat) => "Só `NÍVEL: mensagem`, o formato do Uvicorn.",
        ("python", Use::Suite) => "Só o `unittest`. Para o pytest, use **Outro comando**.",
        ("python", Use::CleanBuild) => "O ambiente virtual precisa de rede para voltar, e o resto ocupa pouco.",
        ("python", Use::LiveActivity) => "Só os testes: nenhum comando de build é reconhecido.",
        ("go", Use::Port) => "Só o anúncio do Gin e o do Echo.",
        ("go", Use::LogFormat) => "Só o formato de texto do `slog`.",
        ("go", Use::CleanBuild) => "O build fica no cache do Go, fora da worktree.",
        _ => "",
    }
}

fn table() -> String {
    let labels: Vec<&str> = PROFILES.iter().map(|p| p.label()).collect();
    let mut out = format!("| Função | {} |\n|{}\n", labels.join(" | "), " --- |".repeat(labels.len() + 1));
    let mut notes = String::new();
    let mut count = 0;
    for (what, title) in USES {
        out.push_str(&format!("| {title} |"));
        for p in PROFILES {
            let gap = gap(p.id(), what);
            let answer = match (works(p.id(), what), gap) {
                (true, "") => "sim",
                (true, _) => "parcial",
                (false, _) => "não",
            };
            out.push_str(&format!(" {answer}"));
            if !gap.is_empty() {
                count += 1;
                out.push_str(&format!(" ({count})"));
                notes.push_str(&format!("{count}. **{}: {title}.** {gap}\n", p.label()));
            }
            out.push_str(" |");
        }
        out.push('\n');
    }
    format!("{out}\n{notes}")
}

#[test]
fn suporte_em_dia() {
    let crate_dir = std::env::var_os("CARGO_MANIFEST_DIR").expect("rode pelo cargo");
    let path = Path::new(&crate_dir).join("../..").join(PAGE);
    let page = std::fs::read_to_string(&path).unwrap().replace("\r\n", "\n");
    let (open, close) = ("<!-- suporte -->\n", "<!-- /suporte -->");
    let (head, rest) = page.split_once(open).expect("falta a marca do começo da tabela");
    let (_, tail) = rest.split_once(close).expect("falta a marca do fim da tabela");
    let wanted = format!("{head}{open}\n{}\n{close}{tail}", table());
    if page == wanted {
        return;
    }
    assert_eq!(
        std::env::var("UPDATE_REFERENCE_DOCS").as_deref(),
        Ok("1"),
        "{PAGE} está desatualizada. Rode `UPDATE_REFERENCE_DOCS=1 cargo test -p av-core suporte_em_dia`."
    );
    std::fs::write(&path, wanted).unwrap();
}

#[test]
fn todo_nao_tem_motivo_e_o_que_so_vale_em_parte_nao_vira_sim() {
    for p in PROFILES {
        for (what, title) in USES {
            assert!(works(p.id(), what) || !gap(p.id(), what).is_empty(), "{}: diga por que não há \"{title}\"", p.id());
        }
        let commands = p.dev_commands();
        assert!(
            (!commands.test.is_empty() && !commands.build.is_empty()) || !gap(p.id(), Use::LiveActivity).is_empty(),
            "{}: só reconhece teste ou só build, e isso é parcial",
            p.id()
        );
    }
}
