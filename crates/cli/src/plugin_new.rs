//! `av plugin new`: gera a pasta de um plugin a partir dos modelos embutidos na CLI
//! (`crates/cli/templates/plugin/`, e o código Rust de `crates/plugin-sdk/examples/modelo.rs`, que compila como
//! exemplo do SDK com todas as contribuições).
//!
//! - **O SDK vai junto:** no Rust, uma cópia do `av-plugin-sdk` em `sdk/` (o plugin compila sem o repositório);
//!   em TypeScript e Python, o SDK de arquivo único e sem dependências (`crates/plugin-sdk/ts` e `python`) ao lado
//!   do `main`: no sandbox não há rede nem `node_modules`/`pip` de fora da pasta do plugin.
//! - **TypeScript e Python usam o interpretador do sistema** (o primeiro `node`/`python3` do `PATH` numa pasta do
//!   sistema, senão `/usr/bin/...`): a regra do sandbox não muda, e o `validate` explica quando ele falta.
//! - **Os modelos são de linha:** `{{nome}}` vira o valor, e uma linha com `{{#flag}}` (ou `{{^flag}}`) abre um
//!   trecho que só fica com a flag ligada (desligada), até a linha com `{{/flag}}`. As linhas das marcas saem.
//! - **O resultado passa no `av plugin validate`** (o teste confere cada combinação), e nada é executado.

use std::path::{Path, PathBuf};

use anyhow::{Context, bail};
use clap::ValueEnum;

/// A linguagem do plugin gerado.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum Lang {
    /// Rust, sobre o `av-plugin-sdk` (copiado para `sdk/`).
    Rust,
    /// TypeScript no `node` do sistema (22.18 ou mais novo), sem compilar e sem dependências.
    Ts,
    /// Python no `python3` do sistema, só com a biblioteca padrão.
    Python,
}

/// O que o plugin oferece (`[contributes]` do manifesto).
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum Contribution {
    /// Recebe as mudanças das tarefas.
    Events,
    /// Ferramentas para os agents.
    Tools,
    /// Fonte de work items.
    WorkItems,
    /// Tela própria no app, com os componentes do ui-sdk (inclui `tools`, que ela chama).
    Screen,
}

/// Um arquivo gerado: caminho relativo, conteúdo e se é executável.
#[derive(Debug, Clone)]
pub struct File {
    pub path: PathBuf,
    pub content: String,
    #[cfg(unix)]
    pub executable: bool,
}

const MANIFEST: &str = include_str!("../templates/plugin/plugin.toml");
const SCHEMA: &str = include_str!("../templates/plugin/settings.schema.json");
const README: &str = include_str!("../templates/plugin/README.md");
const SCREEN: &str = include_str!("../templates/plugin/ui/tela.html");
const RUST_CARGO: &str = include_str!("../templates/plugin/rust/Cargo.toml");
const RUST_SDK_CARGO: &str = include_str!("../templates/plugin/rust/sdk-Cargo.toml");
const RUST_BIN: &str = include_str!("../templates/plugin/rust/bin-plugin");
const RUST_GITIGNORE: &str = include_str!("../templates/plugin/rust/gitignore");
const RUST_MAIN: &str = include_str!("../../plugin-sdk/examples/modelo.rs");
const RUST_SDK: &str = include_str!("../../plugin-sdk/src/lib.rs");
const TS_MAIN: &str = include_str!("../templates/plugin/ts/main.ts");
const TS_PACKAGE: &str = include_str!("../templates/plugin/ts/package.json");
const TS_CONFIG: &str = include_str!("../templates/plugin/ts/tsconfig.json");
const TS_SDK: &str = include_str!("../../plugin-sdk/ts/av-plugin-sdk.ts");
const PYTHON_MAIN: &str = include_str!("../templates/plugin/python/main.py");
const PYTHON_SDK: &str = include_str!("../../plugin-sdk/python/av_plugin_sdk.py");

impl Lang {
    /// O interpretador do sistema que o modelo usa (`None`: um binário compilado em `bin/`).
    pub fn interpreter(self) -> Option<&'static str> {
        match self {
            Lang::Rust => None,
            Lang::Ts => Some("node"),
            Lang::Python => Some("python3"),
        }
    }
}

/// O caminho do interpretador para o manifesto: o primeiro `name` do `PATH` numa pasta do sistema (que o
/// sandbox monta), senão `/usr/bin/<name>`. Caminho com caractere fora do comum também cai no padrão (vai
/// para o TOML).
pub fn system_interpreter(name: &str) -> String {
    let fallback = format!("/usr/bin/{name}");
    let Some(path) = std::env::var_os("PATH") else { return fallback };
    std::env::split_paths(&path)
        .filter(|dir| ["/usr", "/bin", "/sbin", "/lib"].iter().any(|root| dir.starts_with(root)))
        .map(|dir| dir.join(name))
        .find(|candidate| candidate.is_file())
        .map(|candidate| candidate.display().to_string())
        .filter(|text| text.chars().all(|c| c.is_ascii_alphanumeric() || "/._+-".contains(c)))
        .unwrap_or(fallback)
}

/// O nome legível a partir do id (`meu-plugin` → `Meu plugin`).
fn display_name(id: &str) -> String {
    let words = id.replace('-', " ");
    let mut chars = words.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// Os arquivos do plugin (função pura; [`generate`] grava). `interpreter`: o caminho do `node`/`python3` (sem uso
/// no Rust).
pub fn files(id: &str, lang: Lang, contributes: &[Contribution], interpreter: &str) -> Vec<File> {
    // A tela só fala com o plugin pelas ferramentas dele.
    let has = |c: Contribution| contributes.contains(&c) || (c == Contribution::Tools && contributes.contains(&Contribution::Screen));
    let name = display_name(id);
    let label: String = name.chars().take(40).collect();
    // No sandbox o diretório de trabalho é `data/`, dentro da pasta do plugin: o script ao lado do manifesto é
    // `../main.*`.
    let command = match lang {
        Lang::Rust => "[\"bin/plugin\"]".to_owned(),
        Lang::Ts => format!("[\"{interpreter}\", \"../main.ts\"]"),
        Lang::Python => format!("[\"{interpreter}\", \"../main.py\"]"),
    };
    // A ferramenta de exemplo conta as tarefas pela ponte, que pede `tasks:read`.
    let scopes = if has(Contribution::Tools) { "\"tasks:read\"" } else { "" };
    let vars = [
        ("id", id),
        ("name", &name),
        ("label", &label),
        ("command", &command),
        ("scopes", scopes),
        ("sdk_version", env!("CARGO_PKG_VERSION")),
        ("interpreter", interpreter),
    ];
    let flags = [
        ("events", has(Contribution::Events)),
        ("tools", has(Contribution::Tools)),
        ("work_items", has(Contribution::WorkItems)),
        ("screen", has(Contribution::Screen)),
        // O que usa `PluginError` no TypeScript, que recusa import sem uso.
        ("refuses", has(Contribution::WorkItems) || has(Contribution::Screen)),
        ("rust", lang == Lang::Rust),
        ("ts", lang == Lang::Ts),
        ("python", lang == Lang::Python),
        ("modelo", false),
    ];
    let text = |template: &str| render(template, &vars, &flags);
    let file = |path: &str, content: String| File { path: path.into(), content, #[cfg(unix)] executable: false };
    let mut out = vec![
        file("plugin.toml", text(MANIFEST)),
        file("settings.schema.json", SCHEMA.to_owned()),
        file("README.md", text(README)),
    ];
    if has(Contribution::Screen) {
        out.push(file("ui/tela.html", text(SCREEN)));
    }
    match lang {
        Lang::Rust => {
            out.push(file("Cargo.toml", text(RUST_CARGO)));
            out.push(file(".gitignore", RUST_GITIGNORE.to_owned()));
            out.push(file("src/main.rs", text(RUST_MAIN)));
            out.push(file("sdk/Cargo.toml", text(RUST_SDK_CARGO)));
            // O SDK vai como está: os `{{...}}` dele são texto.
            out.push(file("sdk/src/lib.rs", RUST_SDK.to_owned()));
            let bin = file("bin/plugin", text(RUST_BIN));
            #[cfg(unix)]
            let bin = File { executable: true, ..bin };
            out.push(bin);
        }
        Lang::Ts => {
            out.push(file("main.ts", text(TS_MAIN)));
            out.push(file("package.json", text(TS_PACKAGE)));
            out.push(file("tsconfig.json", TS_CONFIG.to_owned()));
            out.push(file("av-plugin-sdk.ts", TS_SDK.to_owned()));
        }
        Lang::Python => {
            out.push(file("main.py", text(PYTHON_MAIN)));
            out.push(file("av_plugin_sdk.py", PYTHON_SDK.to_owned()));
        }
    }
    out
}

/// Aplica o modelo: troca `{{nome}}` e guarda ou tira os trechos das flags.
pub fn render(template: &str, vars: &[(&str, &str)], flags: &[(&str, bool)]) -> String {
    let flag = |name: &str| flags.iter().find(|(n, _)| *n == name).is_some_and(|(_, on)| *on);
    // Cada trecho aberto: se o que está dentro fica.
    let mut stack: Vec<bool> = Vec::new();
    let mut out = String::new();
    for line in template.split_inclusive('\n') {
        if let Some((kind, name)) = marker(line) {
            match kind {
                '#' => stack.push(flag(name)),
                '^' => stack.push(!flag(name)),
                _ => {
                    stack.pop();
                }
            }
            continue;
        }
        if stack.iter().all(|keep| *keep) {
            let mut line = line.to_owned();
            for (key, value) in vars {
                line = line.replace(&format!("{{{{{key}}}}}"), value);
            }
            out.push_str(&line);
        }
    }
    out
}

/// A marca de trecho da linha: `{{#nome}}`, `{{^nome}}` ou `{{/nome}}`, com `nome` em `[a-z_]`.
fn marker(line: &str) -> Option<(char, &str)> {
    let start = line.find("{{")?;
    let rest = &line[start + 2..];
    let kind = rest.chars().next().filter(|c| matches!(c, '#' | '^' | '/'))?;
    let end = rest.find("}}")?;
    let name = &rest[1..end];
    (!name.is_empty() && name.chars().all(|c| c.is_ascii_lowercase() || c == '_')).then_some((kind, name))
}

/// Grava o plugin em `parent/<id>` (que não pode existir) e devolve a pasta.
pub fn generate(parent: &Path, id: &str, lang: Lang, contributes: &[Contribution]) -> anyhow::Result<PathBuf> {
    if !av_daemon::plugin_dev::valid_id(id) {
        bail!("id inválido: {id} (use ^[a-z][a-z0-9-]{{1,31}}$, como `meu-plugin`)");
    }
    if av_daemon::plugin_dev::reserved_id(id) {
        bail!("`{id}` é o id de um plugin que já vem com o app; escolha outro");
    }
    let dir = parent.join(id);
    if dir.exists() {
        bail!("{} já existe", dir.display());
    }
    let interpreter = lang.interpreter().map(system_interpreter).unwrap_or_default();
    for file in files(id, lang, contributes, &interpreter) {
        let path = dir.join(&file.path);
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder).with_context(|| format!("não deu para criar {}", folder.display()))?;
        }
        std::fs::write(&path, &file.content).with_context(|| format!("não deu para gravar {}", path.display()))?;
        #[cfg(unix)]
        if file.executable {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))?;
        }
    }
    Ok(dir)
}

/// O caminho para colar num comando: entre aspas se tiver espaço.
pub fn quoted(path: &Path) -> String {
    let path = path.display().to_string();
    if path.contains(char::is_whitespace) { format!("\"{path}\"") } else { path }
}

/// Os próximos passos, depois de gerar.
pub fn next_steps(dir: &Path, id: &str, lang: Lang) -> String {
    let build = match lang {
        Lang::Rust => "cargo build --release && cp target/release/plugin bin/plugin\n  ",
        Lang::Ts | Lang::Python => "",
    };
    format!(
        "plugin {id} gerado em {}\npróximos passos:\n  cd {}\n  {build}av plugin check --run .\n  av plugin dev .\n  av plugin enable {id}\n",
        dir.display(),
        quoted(dir)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modelo_troca_variaveis_e_guarda_so_os_trechos_ligados() {
        let template = "a {{id}}\n# {{#x}}\nx ligado\n# {{^y}}\nsem y\n# {{/y}}\n# {{/x}}\n<!-- {{#y}} -->\ny\n<!-- {{/y}} -->\nfim {{id}}\n";
        assert_eq!(render(template, &[("id", "p")], &[("x", true), ("y", false)]), "a p\nx ligado\nsem y\nfim p\n");
        assert_eq!(render(template, &[("id", "p")], &[("x", false), ("y", true)]), "a p\ny\nfim p\n");
        // `{{...}}` que não é marca fica como está.
        assert_eq!(render("as marcas `{{#...}}` saem\n", &[], &[]), "as marcas `{{#...}}` saem\n");
    }

    #[test]
    fn passos_poem_aspas_no_caminho_com_espaco() {
        assert!(next_steps(Path::new("/w/meus plugins/x"), "x", Lang::Python).contains("  cd \"/w/meus plugins/x\"\n"));
        assert!(next_steps(Path::new("/w/x"), "x", Lang::Python).contains("  cd /w/x\n"));
    }

    /// O arquivo principal de cada linguagem.
    fn main_file(lang: Lang) -> &'static str {
        match lang {
            Lang::Rust => "src/main.rs",
            Lang::Ts => "main.ts",
            Lang::Python => "main.py",
        }
    }

    /// O interpretador do modelo existe nesta máquina (Rust não precisa).
    fn has_interpreter(lang: Lang) -> bool {
        lang.interpreter().is_none_or(|name| Path::new(&system_interpreter(name)).is_file())
    }

    #[test]
    fn cada_combinacao_gerada_passa_no_validate() {
        let all = [Contribution::Events, Contribution::Tools, Contribution::WorkItems, Contribution::Screen];
        for lang in [Lang::Rust, Lang::Ts, Lang::Python] {
            for mask in 0..16u8 {
                let chosen: Vec<Contribution> =
                    all.iter().enumerate().filter(|(i, _)| mask & (1 << i) != 0).map(|(_, c)| *c).collect();
                let tmp = tempfile::tempdir().unwrap();
                let dir = generate(tmp.path(), "meu-plugin", lang, &chosen).unwrap();
                let main = std::fs::read_to_string(dir.join(main_file(lang))).unwrap();
                assert!(!main.contains("{{") && !main.contains("modelo que o `av plugin new`"), "{lang:?} {chosen:?}: {main}");
                let readme = std::fs::read_to_string(dir.join("README.md")).unwrap();
                assert!(!readme.contains("{{") && !readme.contains("<!--"), "{readme}");
                let screen = chosen.contains(&Contribution::Screen);
                let offers_tools = screen || chosen.contains(&Contribution::Tools);
                assert_eq!(main.contains("ui://meu-plugin/tela.html"), screen, "{lang:?} {chosen:?}");
                assert_eq!(dir.join("ui/tela.html").is_file(), screen, "{lang:?} {chosen:?}");
                let (changes, tools, items) = match lang {
                    Lang::Rust => ("fn changes", "fn call_tool", "fn list_work_items"),
                    Lang::Ts => ("changes(ctx", "async callTool", "listWorkItems("),
                    Lang::Python => ("def changes", "def call_tool", "def list_work_items"),
                };
                assert_eq!(main.contains(changes), chosen.contains(&Contribution::Events), "{lang:?} {chosen:?}");
                assert_eq!(main.contains(tools), offers_tools, "{lang:?} {chosen:?}");
                assert_eq!(main.contains(items), chosen.contains(&Contribution::WorkItems), "{lang:?} {chosen:?}");
                if !has_interpreter(lang) {
                    eprintln!("pulando o validate de {lang:?}: o interpretador do sistema não existe aqui");
                    continue;
                }
                let v = av_daemon::plugin_dev::validate(&dir);
                assert!(v.error.is_none(), "{lang:?} {chosen:?}: {v:?}");
                #[cfg(target_os = "linux")]
                assert!(v.ok(), "{lang:?} {chosen:?}: {v:?}");
                let m = v.manifest.unwrap();
                assert_eq!(m.contributes.events, chosen.contains(&Contribution::Events));
                assert_eq!(m.contributes.tools, offers_tools);
                assert_eq!(m.contributes.actions.len(), usize::from(screen));
                assert_eq!(m.contributes.work_items.is_some(), chosen.contains(&Contribution::WorkItems));
                assert_eq!(m.name, "Meu plugin");
            }
        }
        let tmp = tempfile::tempdir().unwrap();
        let rust = generate(tmp.path(), "com-sdk", Lang::Rust, &[]).unwrap();
        assert!(std::fs::read_to_string(rust.join("sdk/src/lib.rs")).unwrap().contains("pub trait Plugin"));
        let ts = generate(tmp.path(), "em-ts", Lang::Ts, &[]).unwrap();
        assert!(std::fs::read_to_string(ts.join("av-plugin-sdk.ts")).unwrap().contains("export function run"));
        let python = generate(tmp.path(), "em-python", Lang::Python, &[]).unwrap();
        assert!(std::fs::read_to_string(python.join("av_plugin_sdk.py")).unwrap().contains("def run("));
    }

    /// O sandbox está pronto? Sem ele, o teste pula, menos com `AV_REQUIRE_SANDBOX=1` (o CI).
    fn sandbox_ready() -> bool {
        match av_daemon::plugin_dev::sandbox() {
            av_daemon::plugin_dev::Availability::Ready { .. } => true,
            av_daemon::plugin_dev::Availability::Unavailable { reason, .. } => {
                if std::env::var("AV_REQUIRE_SANDBOX").as_deref() == Ok("1") {
                    panic!("AV_REQUIRE_SANDBOX=1, mas o sandbox está indisponível: {reason}");
                }
                eprintln!("pulando o teste: sandbox indisponível ({reason})");
                false
            }
        }
    }

    /// O exemplo `modelo` do SDK compilado (o código do modelo Rust com todas as contribuições), que o
    /// `cargo test` do workspace compila. Procura na pasta `target/`, o mais novo.
    fn compiled_rust_model() -> Option<PathBuf> {
        let exe = std::env::current_exe().ok()?;
        let target = exe.ancestors().find(|dir| dir.file_name().is_some_and(|n| n == "target"))?.to_path_buf();
        fn search(dir: &Path, depth: usize, found: &mut Vec<PathBuf>) {
            let Ok(entries) = std::fs::read_dir(dir) else { return };
            for entry in entries.flatten() {
                let path = entry.path();
                let name = entry.file_name().to_string_lossy().into_owned();
                if path.is_dir() {
                    if depth > 0 {
                        search(&path, depth - 1, found);
                    }
                } else if (name == "modelo" || name.starts_with("modelo-")) && !name.contains('.') {
                    found.push(path);
                }
            }
        }
        let mut found = Vec::new();
        search(&target, 8, &mut found);
        found.sort_by_key(|p| std::fs::metadata(p).and_then(|m| m.modified()).ok());
        found.pop()
    }

    #[tokio::test]
    async fn cada_modelo_gerado_roda_no_sandbox() {
        if !sandbox_ready() {
            return;
        }
        let all = [Contribution::Events, Contribution::Tools, Contribution::WorkItems, Contribution::Screen];
        for lang in [Lang::Rust, Lang::Ts, Lang::Python] {
            if !has_interpreter(lang) {
                eprintln!("pulando {lang:?}: o interpretador do sistema não existe aqui");
                continue;
            }
            let tmp = tempfile::tempdir().unwrap();
            let dir = generate(tmp.path(), "modelo-gerado", lang, &all).unwrap();
            if lang == Lang::Rust {
                let Some(binary) = compiled_rust_model() else {
                    eprintln!("pulando Rust: o exemplo `modelo` do av-plugin-sdk não foi compilado (rode `cargo test` no workspace)");
                    continue;
                };
                std::fs::copy(binary, dir.join("bin/plugin")).unwrap();
            }
            let report = av_daemon::plugin_dev::check_run(&dir).await.unwrap();
            let steps: Vec<(&str, bool)> = report.steps.iter().map(|s| (s.name.as_str(), s.ok)).collect();
            assert_eq!(
                steps,
                [("sandbox", true), ("initialize", true), ("tools/list", true), ("shutdown", true)],
                "{lang:?}: {report:#?}"
            );
            assert!(report.steps[2].detail.contains("eco, contar_tarefas"), "{lang:?}: {report:#?}");
            assert!(report.log.iter().any(|l| l.contains("no ar")), "{lang:?}: {report:#?}");
        }
    }

    #[test]
    fn id_invalido_ou_pasta_existente_sao_recusados() {
        let tmp = tempfile::tempdir().unwrap();
        assert!(generate(tmp.path(), "Meu", Lang::Rust, &[]).unwrap_err().to_string().contains("id inválido"));
        for id in ["github", "azure-devops"] {
            let refused = generate(tmp.path(), id, Lang::Python, &[Contribution::WorkItems]).unwrap_err().to_string();
            assert!(refused.contains("já vem com o app"), "{refused}");
        }
        generate(tmp.path(), "meu", Lang::Rust, &[]).unwrap();
        assert!(generate(tmp.path(), "meu", Lang::Rust, &[]).unwrap_err().to_string().contains("já existe"));
    }
}
