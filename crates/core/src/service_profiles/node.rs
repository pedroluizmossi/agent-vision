//! Node.js: um script dev/start por package.json, com o gerenciador declarado ou o lockfile
//! mais próximo. A descoberta lê JSON e monta a chamada de um script conhecido; o corpo do
//! script só é interpretado pelo gerenciador quando o usuário inicia o serviço.

use serde::Deserialize;
use std::collections::HashMap;

use super::{
    BuildDir, DevCommand, DevCommands, LanguageProfile, MANIFEST_DEPTH, PortMarker, ProjectFiles, ServiceSuggestion, SourceQuery,
    StackFramePattern, SuggestContext, ancestors, detected, join, parent_dir, reported_path,
};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Package {
    name: Option<String>,
    package_manager: Option<String>,
    #[serde(default)]
    scripts: HashMap<String, String>,
}

impl Package {
    fn read(files: &ProjectFiles, path: &str) -> Option<Self> {
        serde_json::from_str(&files.read(path)?).ok()
    }
}

const MANAGERS: &[(&str, &str)] = &[
    ("npm", "package-lock.json"),
    ("npm", "npm-shrinkwrap.json"),
    ("pnpm", "pnpm-lock.yaml"),
    ("yarn", "yarn.lock"),
    ("bun", "bun.lock"),
    ("bun", "bun.lockb"),
];

pub struct NodeProfile;

impl LanguageProfile for NodeProfile {
    fn test_suite(&self) -> Option<(&'static str, &'static [&'static str])> {
        Some(("node", &["--test"]))
    }

    fn no_tests(&self, output: &str) -> bool {
        output.lines().any(|l| matches!(l.trim(), "# tests 0" | "ℹ tests 0"))
    }

    /// O `node_modules` precisa de rede para voltar, e `dist` e `build` não têm marca.
    fn build_dirs(&self) -> &'static [BuildDir] {
        &[]
    }

    fn generated_dirs(&self) -> &'static [&'static str] {
        &["node_modules", "dist", "build", "out"]
    }

    fn dev_commands(&self) -> DevCommands {
        const MANAGERS: &[&str] = &["npm", "pnpm", "yarn", "bun"];
        DevCommands {
            test: &[
                DevCommand { programs: &["vitest", "jest"], args: &[] },
                DevCommand { programs: MANAGERS, args: &["test"] },
                DevCommand { programs: MANAGERS, args: &["run", "test"] },
                DevCommand { programs: &["node"], args: &["--test"] },
            ],
            build: &[DevCommand { programs: MANAGERS, args: &["build"] }, DevCommand { programs: MANAGERS, args: &["run", "build"] }],
        }
    }

    fn id(&self) -> &'static str {
        "node"
    }
    fn label(&self) -> &'static str {
        "Node.js"
    }
    fn manifests(&self) -> &'static [&'static str] {
        &["package.json"]
    }

    fn suggest(&self, files: &ProjectFiles, _ctx: &SuggestContext) -> Vec<ServiceSuggestion> {
        files
            .find(self.manifests(), MANIFEST_DEPTH, 40)
            .into_iter()
            .filter_map(|source| {
                let package = Package::read(files, &source)?;
                let script = ["dev", "start"].into_iter().find(|script| {
                    package
                        .scripts
                        .get(*script)
                        .is_some_and(|body| !body.trim().is_empty())
                })?;
                let dir = parent_dir(&source);
                let manager = manager(files, dir, package.package_manager.as_deref())?;
                Some(detected(
                    self,
                    files,
                    &source,
                    dir,
                    package.name.as_deref(),
                    format!("{manager} run {script}"),
                ))
            })
            .collect()
    }

    fn port_markers(&self) -> &'static [PortMarker] {
        &[PortMarker::Url("Local:"), PortMarker::Url("Server listening at")]
    }

    fn stack_frame(&self) -> Option<StackFramePattern> {
        Some(StackFramePattern {
            pattern: r"^\s*at\s+(?:(?<symbol>[^()\r\n]+?) \()?(?:file://)?(?<file>(?:/|\./)[^()\r\n]+?\.(?:[cm]?[jt]s|tsx|jsx)):(?<line>\d+)(?::\d+)?\)?\s*$".to_owned(),
            library: Vec::new(),
        })
    }

    fn log_lines(&self) -> &'static [&'static str] {
        &[]
    }

    fn source_path(&self, _symbol: &str, file: &str) -> Option<SourceQuery> {
        reported_path(
            file,
            &["js", "mjs", "cjs", "ts", "mts", "cts", "tsx", "jsx"],
        )
    }
}

fn manager(files: &ProjectFiles, dir: &str, declared: Option<&str>) -> Option<&'static str> {
    for folder in ancestors(dir) {
        let inherited = (folder != dir)
            .then(|| Package::read(files, &join(folder, "package.json")))
            .flatten()
            .and_then(|p| p.package_manager);
        if let Some(value) = if folder == dir {
            declared
        } else {
            inherited.as_deref()
        } {
            let (name, version) = value.split_once('@')?;
            if version.is_empty() {
                return None;
            }
            return MANAGERS
                .iter()
                .find_map(|(manager, _)| (*manager == name).then_some(*manager));
        }

        let mut found = MANAGERS
            .iter()
            .filter_map(|(manager, lock)| files.is_file(&join(folder, lock)).then_some(*manager));
        if let Some(first) = found.next() {
            // O `bun.lock` ao lado de outro é de quem só experimentou o Bun: vale o outro.
            return found.all(|other| other == first || other == "bun").then_some(first);
        }
    }
    Some("npm")
}

#[cfg(test)]
mod tests {
    use crate::service_profiles::suggestions;

    #[test]
    fn scripts_e_gerenciadores_em_workspaces() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        for (path, text) in [
            (
                "package.json",
                r#"{"packageManager":"pnpm@10","workspaces":["packages/*"]}"#,
            ),
            (
                "packages/web/package.json",
                r#"{"name":"Web","scripts":{"dev":"vite; echo x","start":"node index.js"}}"#,
            ),
            (
                "packages/api/package.json",
                r#"{"name":"API","packageManager":"yarn@4","scripts":{"start":"node index.js"}}"#,
            ),
            (
                "packages/lib/package.json",
                r#"{"scripts":{"test":"vitest"}}"#,
            ),
            (
                "packages/bun/package.json",
                r#"{"packageManager":"bun@1","scripts":{"dev":"runner"}}"#,
            ),
            (
                "packages/outro/package.json",
                r#"{"packageManager":"outro@1","scripts":{"dev":"runner"}}"#,
            ),
            ("nested/solo/package.json", r#"{"scripts":{"dev":"runner"}}"#),
            ("nested/solo/bun.lock", "{}"),
            (
                "nested/npm/package.json",
                r#"{"scripts":{"start":"node index.js"}}"#,
            ),
            ("nested/npm/package-lock.json", "{}"),
            ("nested/npm/bun.lock", "{}"),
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
                ("nested/npm", "npm run start"),
                ("nested/solo", "bun run dev"),
                ("packages/api", "yarn run start"),
                ("packages/bun", "bun run dev"),
                ("packages/web", "pnpm run dev")
            ]
        );
    }
}
