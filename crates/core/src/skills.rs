//! Biblioteca de skills do daemon (decisão 0013): `<dados>/skills/<nome>/SKILL.md` e os arquivos da
//! skill ao lado. O daemon as entrega pelo MCP dele (`skill_get`, `skill_file` e os prompts do terminal),
//! igual para as três CLIs.
//!
//! Regras:
//!
//! - **O nome é a pasta** ([`valid_name`]); a descrição vem do cabeçalho do `SKILL.md`
//!   (`description:` entre as linhas `---`), como nas CLIs.
//! - **Leitura confinada:** [`SkillLibrary::read_file`] só lê arquivo comum dentro da pasta da skill
//!   (sem `..`, sem caminho absoluto, sem seguir link para fora), texto UTF-8, até [`MAX_FILE_BYTES`].
//! - **Importar é copiar** ([`SkillLibrary::import_dir`]): da pasta de skills de uma CLI para a
//!   biblioteca, sem links simbólicos e com tetos ([`MAX_IMPORT_FILES`], [`MAX_IMPORT_BYTES`]). A pasta
//!   da CLI só é lida (decisão 0008).
//! - Onde cada skill vale (toda tarefa, terminal) fica no banco (`settings`, chave `skills`), não aqui.

use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Teto do `SKILL.md`.
pub const MAX_SKILL_BYTES: u64 = 256 * 1024;
/// Teto de um arquivo lido por `skill_file`.
pub const MAX_FILE_BYTES: u64 = 512 * 1024;
/// Arquivos de uma skill importada.
pub const MAX_IMPORT_FILES: usize = 200;
/// Bytes de uma skill importada, somando os arquivos.
pub const MAX_IMPORT_BYTES: u64 = 5 * 1024 * 1024;
/// Caracteres da descrição.
pub const MAX_DESCRIPTION: usize = 1_024;
/// Arquivos listados por skill.
const MAX_LISTED: usize = 200;

/// Uma skill da biblioteca, com onde ela vale.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct Skill {
    pub name: String,
    #[serde(default)]
    pub description: String,
    /// Os outros arquivos da skill (caminhos relativos), além do `SKILL.md`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<String>,
    /// Vale em toda tarefa.
    #[serde(default)]
    pub everywhere: bool,
    /// Vale nas sessões do terminal.
    #[serde(default)]
    pub terminal: bool,
}

/// Onde uma skill vale (`settings`, chave `skills`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct SkillFlags {
    #[serde(default)]
    pub everywhere: bool,
    #[serde(default)]
    pub terminal: bool,
}

/// Uma skill achada na pasta de uma CLI, que pode ser importada.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct SkillCandidate {
    /// De onde veio: `claude`, `codex` ou `omp`.
    pub origin: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    /// Pasta da skill na CLI.
    pub path: String,
    /// Já existe uma skill com o mesmo nome na biblioteca.
    #[serde(default)]
    pub exists: bool,
}

/// `^[a-z0-9][a-z0-9._-]{0,63}$`.
pub fn valid_name(name: &str) -> bool {
    let bytes = name.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= 64
        && bytes[0].is_ascii_alphanumeric()
        && !bytes[0].is_ascii_uppercase()
        && bytes.iter().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"._-".contains(b))
}

/// Confere uma lista de nomes de skill citada por um projeto, preset ou tarefa: nomes válidos, sem repetir.
pub fn validate_names(names: &[String], what: &str) -> Result<Vec<String>, String> {
    if names.len() > 64 {
        return Err(format!("{what}: até 64 skills"));
    }
    let mut out: Vec<String> = Vec::with_capacity(names.len());
    for name in names {
        let name = name.trim().to_owned();
        if !valid_name(&name) {
            return Err(format!("{what}: nome de skill inválido {name:?}"));
        }
        if !out.contains(&name) {
            out.push(name);
        }
    }
    Ok(out)
}

/// A descrição do cabeçalho do `SKILL.md` (`description:` entre as linhas `---`), sem aspas.
pub fn description_of(text: &str) -> String {
    let mut lines = text.lines();
    if lines.next().map(str::trim) != Some("---") {
        return String::new();
    }
    let mut description = String::new();
    let mut in_description = false;
    for line in lines {
        if line.trim() == "---" {
            break;
        }
        if let Some(value) = line.strip_prefix("description:") {
            let value = value.trim();
            // Bloco (`|`, `>`) ou texto simples que continua nas linhas recuadas seguintes.
            in_description = true;
            if !matches!(value, "|" | ">" | "|-" | ">-" | "") {
                description = value.trim_matches(['"', '\'']).to_owned();
            }
            continue;
        }
        if in_description {
            if line.starts_with([' ', '\t']) {
                if !description.is_empty() {
                    description.push(' ');
                }
                description.push_str(line.trim());
                continue;
            }
            in_description = false;
        }
    }
    description.chars().take(MAX_DESCRIPTION).collect()
}

/// Caminho relativo seguro: sem `..`, sem raiz, sem `.` sozinho.
fn safe_relative(path: &str) -> Option<PathBuf> {
    let rel = Path::new(path.trim());
    if path.trim().is_empty() || rel.is_absolute() {
        return None;
    }
    let mut out = PathBuf::new();
    for part in rel.components() {
        match part {
            Component::Normal(p) => out.push(p),
            Component::CurDir => {}
            _ => return None,
        }
    }
    (!out.as_os_str().is_empty()).then_some(out)
}

/// A biblioteca numa pasta.
#[derive(Debug, Clone)]
pub struct SkillLibrary {
    dir: PathBuf,
}

impl SkillLibrary {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn skill_dir(&self, name: &str) -> anyhow::Result<PathBuf> {
        anyhow::ensure!(valid_name(name), "nome de skill inválido: {name:?}");
        Ok(self.dir.join(name))
    }

    /// As skills da biblioteca, por nome. As flags vêm de quem chama.
    pub fn list(&self) -> anyhow::Result<Vec<Skill>> {
        let Ok(entries) = std::fs::read_dir(&self.dir) else { return Ok(Vec::new()) };
        let mut out = Vec::new();
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if !valid_name(&name) || !entry.file_type().is_ok_and(|t| t.is_dir()) {
                continue;
            }
            let Ok(text) = self.read(&name) else { continue };
            out.push(Skill {
                description: description_of(&text),
                files: list_files(&entry.path()),
                name,
                everywhere: false,
                terminal: false,
            });
        }
        out.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(out)
    }

    pub fn exists(&self, name: &str) -> bool {
        self.skill_dir(name).is_ok_and(|dir| dir.join("SKILL.md").is_file())
    }

    /// O `SKILL.md` da skill.
    pub fn read(&self, name: &str) -> anyhow::Result<String> {
        let path = self.skill_dir(name)?.join("SKILL.md");
        read_text(&path, MAX_SKILL_BYTES).map_err(|e| anyhow::anyhow!("skill {name}: {e}"))
    }

    /// Um arquivo da skill, confinado à pasta dela.
    pub fn read_file(&self, name: &str, path: &str) -> anyhow::Result<String> {
        let dir = self.skill_dir(name)?;
        let rel = safe_relative(path).ok_or_else(|| anyhow::anyhow!("caminho inválido: {path:?}"))?;
        let root = dir.canonicalize().map_err(|_| anyhow::anyhow!("skill não encontrada: {name}"))?;
        let full = dir.join(rel).canonicalize().map_err(|_| anyhow::anyhow!("arquivo não encontrado: {path}"))?;
        anyhow::ensure!(full.starts_with(&root) && full.is_file(), "arquivo não encontrado: {path}");
        read_text(&full, MAX_FILE_BYTES)
    }

    /// Cria ou troca o `SKILL.md` (os outros arquivos ficam).
    pub fn write(&self, name: &str, content: &str) -> anyhow::Result<()> {
        anyhow::ensure!(content.len() as u64 <= MAX_SKILL_BYTES, "o SKILL.md passa de {MAX_SKILL_BYTES} bytes");
        anyhow::ensure!(!content.trim().is_empty(), "o SKILL.md não pode ficar vazio");
        let dir = self.skill_dir(name)?;
        std::fs::create_dir_all(&dir)?;
        let tmp = dir.join(".SKILL.md.tmp");
        std::fs::write(&tmp, content)?;
        std::fs::rename(tmp, dir.join("SKILL.md"))?;
        Ok(())
    }

    /// Grava um arquivo de texto da skill (já existente), confinado à pasta dela.
    pub fn write_file(&self, name: &str, path: &str, content: &str) -> anyhow::Result<()> {
        let dir = self.skill_dir(name)?;
        anyhow::ensure!(dir.join("SKILL.md").is_file(), "skill não encontrada: {name}");
        let rel = safe_relative(path).ok_or_else(|| anyhow::anyhow!("caminho inválido: {path:?}"))?;
        anyhow::ensure!(rel != Path::new("SKILL.md"), "o SKILL.md vai pelo conteúdo da skill");
        anyhow::ensure!(content.len() as u64 <= MAX_FILE_BYTES, "{path} passa de {MAX_FILE_BYTES} bytes");
        let target = dir.join(rel);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)?;
        }
        anyhow::ensure!(!target.is_symlink(), "caminho inválido: {path:?}");
        std::fs::write(target, content)?;
        Ok(())
    }

    pub fn delete(&self, name: &str) -> anyhow::Result<bool> {
        let dir = self.skill_dir(name)?;
        if !dir.is_dir() {
            return Ok(false);
        }
        std::fs::remove_dir_all(dir)?;
        Ok(true)
    }

    /// Copia a skill da pasta `source` (de uma CLI) para a biblioteca como `name`, trocando a que existir.
    pub fn import_dir(&self, source: &Path, name: &str) -> anyhow::Result<()> {
        let target = self.skill_dir(name)?;
        anyhow::ensure!(source.join("SKILL.md").is_file(), "{} não tem SKILL.md", source.display());
        std::fs::create_dir_all(&self.dir)?;
        let staging = self.dir.join(format!(".import-{name}-{}", uuid::Uuid::new_v4()));
        let copied = copy_tree(source, &staging);
        if let Err(e) = copied {
            let _ = std::fs::remove_dir_all(&staging);
            return Err(e);
        }
        if target.exists() {
            std::fs::remove_dir_all(&target)?;
        }
        std::fs::rename(&staging, &target)?;
        Ok(())
    }

    /// As skills das pastas `roots` (`(origem, pasta)`), para importar.
    pub fn candidates(&self, roots: &[(&str, PathBuf)]) -> Vec<SkillCandidate> {
        let mut out = Vec::new();
        for (origin, root) in roots {
            let Ok(entries) = std::fs::read_dir(root) else { continue };
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                let path = entry.path();
                if !valid_name(&name) || !path.join("SKILL.md").is_file() {
                    continue;
                }
                let description = read_text(&path.join("SKILL.md"), MAX_SKILL_BYTES).map(|t| description_of(&t)).unwrap_or_default();
                out.push(SkillCandidate {
                    origin: (*origin).to_owned(),
                    exists: self.exists(&name),
                    name,
                    description,
                    path: path.display().to_string(),
                });
            }
        }
        out.sort_by(|a, b| (&a.name, &a.origin).cmp(&(&b.name, &b.origin)));
        out
    }
}

/// Texto UTF-8 até `max` bytes.
fn read_text(path: &Path, max: u64) -> anyhow::Result<String> {
    let meta = std::fs::metadata(path)?;
    anyhow::ensure!(meta.len() <= max, "arquivo maior que {max} bytes");
    let bytes = std::fs::read(path)?;
    String::from_utf8(bytes).map_err(|_| anyhow::anyhow!("o arquivo não é texto UTF-8"))
}

/// Os arquivos de uma skill (sem o `SKILL.md`), relativos, sem seguir links.
fn list_files(dir: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(current) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&current) else { continue };
        for entry in entries.flatten() {
            let Ok(kind) = entry.file_type() else { continue };
            let path = entry.path();
            if kind.is_dir() {
                stack.push(path);
            } else if kind.is_file()
                && let Ok(rel) = path.strip_prefix(dir)
            {
                let rel = rel.to_string_lossy().into_owned();
                if rel != "SKILL.md" && !rel.starts_with('.') {
                    out.push(rel);
                }
            }
            if out.len() >= MAX_LISTED {
                break;
            }
        }
    }
    out.sort();
    out
}

/// Copia `source` para `target` (nova), sem links simbólicos, com os tetos da importação.
fn copy_tree(source: &Path, target: &Path) -> anyhow::Result<()> {
    let mut files = 0usize;
    let mut bytes = 0u64;
    let mut stack = vec![(source.to_path_buf(), target.to_path_buf())];
    std::fs::create_dir_all(target)?;
    while let Some((from, to)) = stack.pop() {
        for entry in std::fs::read_dir(&from)? {
            let entry = entry?;
            let kind = entry.file_type()?;
            let name = entry.file_name();
            if name.to_string_lossy().starts_with('.') && name != ".gitkeep" {
                continue;
            }
            let dest = to.join(&name);
            if kind.is_dir() {
                std::fs::create_dir_all(&dest)?;
                stack.push((entry.path(), dest));
            } else if kind.is_file() {
                files += 1;
                bytes += entry.metadata()?.len();
                anyhow::ensure!(files <= MAX_IMPORT_FILES, "a skill passa de {MAX_IMPORT_FILES} arquivos");
                anyhow::ensure!(bytes <= MAX_IMPORT_BYTES, "a skill passa de {} MiB", MAX_IMPORT_BYTES / 1024 / 1024);
                std::fs::copy(entry.path(), dest)?;
            }
            // Links simbólicos ficam de fora: poderiam apontar para fora da skill.
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SKILL: &str = "---\nname: revisar\ndescription: Revisa o diff\n  com cuidado.\n---\n\n# Revisar\nPasso 1.\n";

    #[test]
    fn le_a_descricao_do_cabecalho() {
        assert_eq!(description_of("---\nname: x\ndescription: \"Faz X.\"\n---\ncorpo"), "Faz X.");
        assert_eq!(description_of("---\ndescription: >-\n  linha um\n  linha dois\nname: x\n---"), "linha um linha dois");
        assert_eq!(description_of("# sem cabeçalho\ndescription: não"), "");
    }

    #[test]
    fn nomes_validos() {
        for ok in ["revisar", "ai-memory-handoff", "v2.lint", "a"] {
            assert!(valid_name(ok), "{ok}");
        }
        for bad in ["", "-x", "Revisar", "a b", "../x", ".oculta", &"x".repeat(65)] {
            assert!(!valid_name(bad), "{bad}");
        }
    }

    #[test]
    fn grava_lista_le_e_confina_arquivos() {
        let dir = tempfile::tempdir().unwrap();
        let library = SkillLibrary::new(dir.path().join("skills"));
        assert!(library.list().unwrap().is_empty());
        library.write("revisar", SKILL).unwrap();
        std::fs::create_dir_all(dir.path().join("skills/revisar/refs")).unwrap();
        std::fs::write(dir.path().join("skills/revisar/refs/guia.md"), "guia").unwrap();
        std::fs::write(dir.path().join("segredo.txt"), "não").unwrap();
        std::os::unix::fs::symlink(dir.path().join("segredo.txt"), dir.path().join("skills/revisar/link.txt")).unwrap();

        let list = library.list().unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].description, "Revisa o diff com cuidado.");
        assert_eq!(list[0].files, ["refs/guia.md"]);
        assert_eq!(library.read_file("revisar", "refs/guia.md").unwrap(), "guia");
        for bad in ["../../segredo.txt", "/etc/passwd", "link.txt", "refs", ""] {
            assert!(library.read_file("revisar", bad).is_err(), "{bad}");
        }
        assert!(library.read("../x").is_err());
        assert!(library.write("revisar", "  ").is_err());
        assert!(library.delete("revisar").unwrap());
        assert!(!library.exists("revisar"));
    }

    #[test]
    fn importa_copiando_sem_links() {
        let dir = tempfile::tempdir().unwrap();
        let cli = dir.path().join("cli-skills");
        std::fs::create_dir_all(cli.join("revisar/scripts")).unwrap();
        std::fs::write(cli.join("revisar/SKILL.md"), SKILL).unwrap();
        std::fs::write(cli.join("revisar/scripts/rodar.sh"), "echo").unwrap();
        std::os::unix::fs::symlink("/etc/passwd", cli.join("revisar/fora")).unwrap();
        std::fs::create_dir_all(cli.join("sem-skill")).unwrap();
        let library = SkillLibrary::new(dir.path().join("skills"));

        let found = library.candidates(&[("claude", cli.clone())]);
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].name.as_str(), found[0].exists), ("revisar", false));
        library.import_dir(&cli.join("revisar"), "revisar").unwrap();
        assert_eq!(library.list().unwrap()[0].files, ["scripts/rodar.sh"]);
        assert!(!dir.path().join("skills/revisar/fora").exists());
        assert!(library.candidates(&[("claude", cli)])[0].exists);
    }
}
