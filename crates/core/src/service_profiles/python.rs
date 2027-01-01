//! Python: reconhece manage.py do Django ou um objeto FastAPI/Starlette em arquivos convencionais
//! de um projeto com pyproject.toml. O comando usa uv sem sincronizar, um venv existente ou python3
//! (no Windows, `python` e o `.venv/Scripts/python.exe`; no cmd, com `\` no caminho).
//! A descoberta não importa módulos nem ativa o ambiente virtual.

use super::{
    BuildDir, DevCommand, DevCommands, LanguageProfile, MANIFEST_DEPTH, PortMarker, ProjectFiles, ServiceSuggestion, SourceQuery,
    StackFramePattern, SuggestContext, ancestors, detected, join, parent_dir, reported_path,
};
use crate::shell::Syntax;

pub struct PythonProfile;

impl LanguageProfile for PythonProfile {
    fn test_suite(&self) -> Option<(&'static str, &'static [&'static str])> {
        Some((if cfg!(windows) { "python" } else { "python3" }, &["-I", "-B", "-m", "unittest", "discover"]))
    }

    fn no_tests(&self, output: &str) -> bool {
        output.contains("Ran 0 tests in ")
    }

    /// O ambiente virtual precisa de rede para voltar, e o resto ocupa pouco.
    fn build_dirs(&self) -> &'static [BuildDir] {
        &[]
    }

    fn generated_dirs(&self) -> &'static [&'static str] {
        &["venv", "__pycache__", "build", "dist"]
    }

    fn dev_commands(&self) -> DevCommands {
        DevCommands {
            test: &[
                DevCommand { programs: &["pytest"], args: &[] },
                DevCommand { programs: &["python", "python3", "py"], args: &["-m", "unittest"] },
            ],
            build: &[],
        }
    }

    fn id(&self) -> &'static str {
        "python"
    }
    fn label(&self) -> &'static str {
        "Python"
    }
    fn manifests(&self) -> &'static [&'static str] {
        &["pyproject.toml", "manage.py"]
    }

    fn suggest(&self, files: &ProjectFiles, ctx: &SuggestContext) -> Vec<ServiceSuggestion> {
        files
            .find(self.manifests(), MANIFEST_DEPTH, 40)
            .into_iter()
            .filter_map(|source| {
                let dir = parent_dir(&source);
                let executable = interpreter(files, dir, ctx.syntax());
                let manage = join(dir, "manage.py");
                if files.read(&manage).is_some_and(|text| {
                    text.contains("DJANGO_SETTINGS_MODULE")
                        && text.contains("execute_from_command_line")
                }) {
                    return Some(detected(
                        self,
                        files,
                        &manage,
                        dir,
                        None,
                        format!("{executable} manage.py runserver"),
                    ));
                }
                if !source.ends_with("pyproject.toml") {
                    return None;
                }
                let data: toml::Table = toml::from_str(&files.read(&source)?).ok()?;
                let name = data
                    .get("project")
                    .and_then(|project| project.get("name"))
                    .and_then(toml::Value::as_str);
                let (target, src_layout) = asgi_target(files, dir)?;
                let app_dir = if src_layout { " --app-dir src" } else { "" };
                Some(detected(
                    self,
                    files,
                    &source,
                    dir,
                    name,
                    format!("{executable} -m uvicorn {target}{app_dir}"),
                ))
            })
            .collect()
    }

    fn port_markers(&self) -> &'static [PortMarker] {
        &[
            PortMarker::Url("Uvicorn running on"),
            PortMarker::Url("Starting development server at"),
            // Flask e Hypercorn; Gunicorn.
            PortMarker::Url("Running on"),
            PortMarker::Url("Listening at:"),
        ]
    }

    fn stack_frame(&self) -> Option<StackFramePattern> {
        Some(StackFramePattern {
            pattern:
                r##"^\s*File "(?<file>[^"\r\n]+\.py)", line (?<line>\d+), in (?<symbol>[^\r\n]+)$"##
                    .to_owned(),
            library: Vec::new(),
        })
    }

    fn log_lines(&self) -> &'static [&'static str] {
        &[r"^(?<level>DEBUG|INFO|WARNING|ERROR|CRITICAL):\s+(?<message>.*)$"]
    }

    fn source_path(&self, _symbol: &str, file: &str) -> Option<SourceQuery> {
        reported_path(file, &["py"])
    }
}

/// O Python do serviço: `uv run`, o do `.venv` mais perto (no Windows, `.venv/Scripts/python.exe`) ou o do `PATH`
/// (`python3`; no Windows, `python`), na sintaxe do shell (`crate::shell::Syntax`).
fn interpreter(files: &ProjectFiles, dir: &str, syntax: Syntax) -> String {
    for (depth, folder) in ancestors(dir).enumerate() {
        if files.is_file(&join(folder, "uv.lock")) {
            return "uv run --no-sync python".into();
        }
        if files.is_file(&join(folder, ".venv/pyvenv.cfg")) {
            return syntax.relative(depth, syntax.venv_python());
        }
    }
    syntax.python().into()
}

fn asgi_target(files: &ProjectFiles, dir: &str) -> Option<(String, bool)> {
    let src = join(dir, "src");
    let candidates = ["main.py", "app.py", "asgi.py", "app/main.py"]
        .into_iter()
        .map(|name| (join(dir, name), false))
        .chain(
            std::iter::once_with(|| files.find_ext(&src, "py", 2, 20))
                .flatten()
                .map(|path| (path, true)),
        );
    for (path, src_layout) in candidates {
        let folder = if src_layout { &src } else { dir };
        let relative = if folder.is_empty() {
            &path
        } else {
            path.strip_prefix(&format!("{folder}/"))?
        };
        let Some(module) = relative
            .strip_suffix(".py")
            .filter(|path| path.split('/').all(identifier))
        else {
            continue;
        };
        let Some(text) = files.read(&path) else {
            continue;
        };
        for line in text
            .lines()
            .filter(|line| !line.starts_with(char::is_whitespace))
        {
            let Some((symbol, value)) = line.split_once('=') else {
                continue;
            };
            let symbol = symbol
                .split_once(':')
                .map_or(symbol, |(name, _)| name)
                .trim();
            if identifier(symbol)
                && ["FastAPI(", "Starlette(", "get_asgi_application("]
                    .iter()
                    .any(|prefix| value.trim_start().starts_with(prefix))
            {
                return Some((format!("{}:{symbol}", module.replace('/', ".")), src_layout));
            }
        }
    }
    None
}

fn identifier(value: &str) -> bool {
    value
        .as_bytes()
        .first()
        .is_some_and(|b| b.is_ascii_alphabetic() || *b == b'_')
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

#[cfg(test)]
mod tests {
    use crate::service_profiles::suggestions_posix as suggestions;

    #[test]
    fn django_e_asgi_com_ambientes_e_sem_importar_codigo() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        for (path, text) in [
            ("api/pyproject.toml", "[project]\nname = 'Pedidos'\n"),
            ("api/uv.lock", "version = 1"),
            (
                "api/src/pedidos/main.py",
                "from fastapi import FastAPI\napp = FastAPI()\n",
            ),
            (
                "admin/manage.py",
                "from django.core.management import execute_from_command_line\n# DJANGO_SETTINGS_MODULE",
            ),
            ("admin/.venv/pyvenv.cfg", "version = 3.13"),
            ("lib/pyproject.toml", "[project]\nname = 'Lib'\n"),
            ("lib/main.py", "# app = FastAPI()"),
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
            [
                ("admin", "./.venv/bin/python manage.py runserver"),
                (
                    "api",
                    "uv run --no-sync python -m uvicorn pedidos.main:app --app-dir src"
                ),
            ]
        );
    }
}
