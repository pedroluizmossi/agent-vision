//! Go: sugere pacotes main na raiz dos módulos ou em cmd/*, considerando o go.work mais próximo.
//! A descoberta só lê fontes e manifestos e monta um comando go run com caminho relativo validado.

use super::{
    BuildDir, DevCommand, DevCommands, LanguageProfile, MANIFEST_DEPTH, PortMarker, ProjectFiles, ServiceSuggestion, SourceQuery,
    StackFramePattern, SuggestContext, ancestors, detected, join, parent_dir, reported_path,
};

pub struct GoProfile;

impl LanguageProfile for GoProfile {
    fn test_suite(&self) -> Option<(&'static str, &'static [&'static str])> {
        Some(("go", &["test", "./..."]))
    }

    fn no_tests(&self, output: &str) -> bool {
        // O `go test` escreve `ok  \t<pacote>` (com espaços antes do tab) para o pacote que rodou testes, e o mesmo com
        // `[no tests to run]` no fim para o que tem o arquivo sem nenhum teste.
        const EMPTY: &str = "[no tests to run]";
        let ran = output.lines().any(|l| l.split_once('\t').is_some_and(|(head, rest)| head.trim_end() == "ok" && !rest.contains(EMPTY)));
        !ran && (output.contains("[no test files]") || output.contains(EMPTY))
    }

    /// O build fica no cache do Go, fora da worktree.
    fn build_dirs(&self) -> &'static [BuildDir] {
        &[]
    }

    fn generated_dirs(&self) -> &'static [&'static str] {
        &["vendor"]
    }

    fn dev_commands(&self) -> DevCommands {
        DevCommands {
            test: &[DevCommand { programs: &["go"], args: &["test"] }],
            build: &[DevCommand { programs: &["go"], args: &["build"] }],
        }
    }

    fn id(&self) -> &'static str {
        "go"
    }
    fn label(&self) -> &'static str {
        "Go"
    }
    fn manifests(&self) -> &'static [&'static str] {
        &["go.mod"]
    }

    fn suggest(&self, files: &ProjectFiles, _ctx: &SuggestContext) -> Vec<ServiceSuggestion> {
        let mut out = Vec::new();
        for source in files.find(self.manifests(), MANIFEST_DEPTH, 30) {
            let dir = parent_dir(&source);
            if !in_workspace(files, dir) {
                continue;
            }
            let Some(text) = files.read(&source) else {
                continue;
            };
            let Some(module) = text.lines().find_map(|line| directive(line, "module")) else {
                continue;
            };
            if has_main(files, dir) {
                out.push(detected(
                    self,
                    files,
                    &source,
                    dir,
                    module_name(module),
                    "go run .".into(),
                ));
            }
            let cmd = join(dir, "cmd");
            let mut folders: Vec<_> = files
                .find_ext(&cmd, "go", 1, 64)
                .into_iter()
                .filter_map(|file| {
                    parent_dir(&file)
                        .strip_prefix(&format!("{cmd}/"))
                        .map(str::to_owned)
                })
                .filter(|name| safe_package(name))
                .collect();
            folders.dedup();
            for name in folders {
                if has_main(files, &join(&cmd, &name)) {
                    out.push(detected(
                        self,
                        files,
                        &source,
                        dir,
                        Some(&name),
                        format!("go run ./cmd/{name}"),
                    ));
                }
            }
        }
        out
    }

    fn port_markers(&self) -> &'static [PortMarker] {
        &[
            PortMarker::Address("[GIN-debug] Listening and serving HTTP on"),
            PortMarker::Address("http server started on"),
        ]
    }

    fn stack_frame(&self) -> Option<StackFramePattern> {
        Some(StackFramePattern {
            pattern: r"^\s*(?<file>[^\r\n:\t]+\.go):(?<line>\d+)(?: \+0x[\da-fA-F]+)?\s*$"
                .to_owned(),
            library: Vec::new(),
        })
    }

    fn log_lines(&self) -> &'static [&'static str] {
        &[r"^time=(?<time>\S+) level=(?<level>DEBUG|INFO|WARN|ERROR) msg=(?<message>.*)$"]
    }

    fn source_path(&self, _symbol: &str, file: &str) -> Option<SourceQuery> {
        reported_path(file, &["go"])
    }
}

fn has_main(files: &ProjectFiles, dir: &str) -> bool {
    let mut sources = files.find_ext(dir, "go", 0, 200);
    sources.retain(|path| !path.ends_with("_test.go"));
    // O `main.go` primeiro: numa pasta grande, ele ficaria depois do corte.
    sources.sort_by_key(|path| path.rsplit('/').next() != Some("main.go"));
    sources
        .into_iter()
        .take(20)
        .any(|path| {
            files.read(&path).is_some_and(|text| {
                let mut header = text.trim_start_matches('\u{feff}');
                loop {
                    header = header.trim_start();
                    // Um gerador à parte (`go run gen.go`), que não é o programa do pacote.
                    if header.starts_with("//go:build ignore") || header.starts_with("// +build ignore") {
                        return false;
                    }
                    if header.starts_with("//") {
                        header = header.split_once('\n').map_or("", |(_, rest)| rest);
                    } else if header.starts_with("/*") {
                        header = header.split_once("*/").map_or("", |(_, rest)| rest);
                    } else {
                        break;
                    }
                }
                header
                    .lines()
                    .next()
                    .and_then(|line| directive(line, "package"))
                    == Some("main")
                    && text.lines().any(|line| {
                        directive(line, "func").is_some_and(|decl| {
                            decl.strip_prefix("main")
                                .is_some_and(|args| args.trim_start().starts_with('('))
                        })
                    })
            })
        })
}

fn safe_package(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with(['.', '-'])
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

fn directive<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    let (name, value) = line.trim().split_once(char::is_whitespace)?;
    (name == key).then(|| uncomment(value))
}

fn uncomment(line: &str) -> &str {
    line.split_once("//").map_or(line, |(left, _)| left).trim()
}

fn in_workspace(files: &ProjectFiles, dir: &str) -> bool {
    for folder in ancestors(dir) {
        let path = join(folder, "go.work");
        if !files.is_file(&path) {
            continue;
        }
        return files.read(&path).is_some_and(|text| {
            workspace_members(files, folder, &text)
                .is_some_and(|members| members.iter().any(|member| member == dir))
        });
    }
    true
}

fn workspace_members(files: &ProjectFiles, folder: &str, text: &str) -> Option<Vec<String>> {
    let mut in_block = false;
    let mut members = Vec::new();
    for line in text.lines().map(uncomment).filter(|line| !line.is_empty()) {
        let entry = if in_block {
            if line == ")" {
                in_block = false;
                continue;
            }
            line
        } else {
            let Some(entry) = directive(line, "use") else {
                continue;
            };
            if entry == "(" {
                in_block = true;
                continue;
            }
            entry
        };
        let path = entry.trim_matches('"').trim_end_matches('/');
        let relative = path.trim_start_matches("./");
        let member = if path == "." {
            folder.to_owned()
        } else if relative.split('/').all(safe_package) {
            join(folder, relative)
        } else {
            return None;
        };
        if members.len() == 80 || !files.is_file(&join(&member, "go.mod")) {
            return None;
        }
        members.push(member);
    }
    (!in_block).then_some(members)
}

/// Nome do módulo para o serviço: o último trecho do caminho, pulando o sufixo de versão maior
/// (`github.com/acme/api/v2` é `api`, não `v2`).
fn module_name(module: &str) -> Option<&str> {
    let mut parts = module.rsplit('/');
    let last = parts.next()?;
    let major = last.strip_prefix('v').is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
    if major { parts.next().or(Some(last)) } else { Some(last) }
}

#[cfg(test)]
mod tests {
    use crate::service_profiles::suggestions;

    #[test]
    fn nome_do_modulo_pula_a_versao_maior() {
        assert_eq!(super::module_name("github.com/acme/api/v2"), Some("api"));
        assert_eq!(super::module_name("github.com/acme/api"), Some("api"));
        assert_eq!(super::module_name("v2"), Some("v2"));
        assert_eq!(super::module_name("github.com/acme/vault"), Some("vault"));
    }

    #[test]
    fn arquivo_de_teste_sem_teste_nao_conta() {
        use crate::service_profiles::LanguageProfile;
        let empty = "ok  \ta\t0.002s [no tests to run]";
        assert!(super::GoProfile.no_tests(&format!("{empty}\n?   \tb\t[no test files]")));
        assert!(!super::GoProfile.no_tests(&format!("{empty}\nok  \tb\t0.01s")));
    }

    #[test]
    fn acha_o_main_em_pasta_grande_e_pula_o_gerador() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        std::fs::write(root.join("go.mod"), "module example.org/api").unwrap();
        std::fs::write(root.join("gen.go"), "//go:build ignore\n\npackage main\nfunc main() {}\n").unwrap();
        assert!(suggestions(root).is_empty(), "`go run .` não roda o gerador");
        for i in 0..15 {
            std::fs::write(root.join(format!("a{i}.go")), "package main\n").unwrap();
            std::fs::write(root.join(format!("a{i}_test.go")), "package main\n").unwrap();
        }
        std::fs::write(root.join("main.go"), "package main\nfunc main() {}\n").unwrap();
        assert_eq!(suggestions(root)[0].input.command, "go run .");
    }

    #[test]
    fn pacotes_executaveis_em_workspace() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        for (path, text) in [
            ("go.work", "go 1.23\nuse (\n  ./api\n  ./utils\n)"),
            ("api/go.mod", "module example.org/api"),
            (
                "api/main.go",
                "/* comentário */\npackage main\nfunc main() {}\n",
            ),
            ("api/cmd/worker/app.go", "package main\nfunc main() {}\n"),
            ("api/cmd/biblioteca/lib.go", "package lib\nfunc X() {}\n"),
            (
                "api/cmd/sem-main/main.go",
                "package main\nfunc helper() {}\n",
            ),
            (
                "api/cmd/fake/main_test.go",
                "package main\nfunc main() {}\n",
            ),
            ("utils/go.mod", "module example.org/utils"),
            ("utils/lib.go", "package utils"),
            ("fora/go.mod", "module example.org/fora"),
            ("fora/main.go", "package main\nfunc main() {}\n"),
        ] {
            let path = root.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        let list = suggestions(root);
        let commands: Vec<_> = list
            .iter()
            .map(|s| (s.input.cwd.as_str(), s.input.command.as_str()))
            .collect();
        assert_eq!(
            commands,
            [("api", "go run ."), ("api", "go run ./cmd/worker")]
        );
        std::fs::write(root.join("go.work"), "go 1.23\nuse (\n ./api\n ../fora\n)").unwrap();
        assert!(suggestions(root).is_empty());
    }
}
