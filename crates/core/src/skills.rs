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
//! - **Mesmo conteúdo, mesmo hash** ([`tree_hash`]): o hash cobre os mesmos arquivos que a importação
//!   copia, então a cópia da biblioteca e a pasta da CLI só têm o mesmo hash quando são iguais. É o que diz
//!   se uma candidata já está na biblioteca ([`CandidateStatus`]), se a skill foi editada depois de
//!   importada e se a CLI tem uma versão nova.
//! - Onde cada skill vale (toda tarefa, terminal) e de onde ela veio ficam no banco (`settings`, chaves
//!   `skills` e `skill_sources`), não aqui.

use std::path::{Component, Path, PathBuf};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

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
    /// De onde a skill foi importada; vazio para a criada no agent-vision.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<SkillSource>,
    /// O conteúdo mudou na biblioteca depois da importação.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub edited: bool,
    /// Como está a pasta da CLI de onde ela veio.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub upstream: Option<Upstream>,
    /// Presets que citam a skill (nomes).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub presets: Vec<String>,
    /// Projetos que citam a skill (nomes).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub projects: Vec<String>,
    /// Espaços de trabalho que citam a skill (nomes).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub workspaces: Vec<String>,
}

/// Onde cada skill vale (`settings`, chave `skills`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct SkillFlags {
    #[serde(default)]
    pub everywhere: bool,
    #[serde(default)]
    pub terminal: bool,
}

/// Em que pasta da CLI a skill está: a do usuário, a de um plugin ou a de um projeto cadastrado.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "core.ts")]
pub enum SkillPlace {
    #[default]
    User,
    Plugin,
    Project,
}

/// A origem de uma skill que veio da loja (ADR 0101): `place_name` é o pacote, e `path`, o item.
pub const STORE_ORIGIN: &str = "store";

/// De onde uma skill da biblioteca foi importada (`settings`, chave `skill_sources`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct SkillSource {
    /// `claude`, `codex`, `omp`, `agents` (a pasta `~/.agents/skills`, lida pelo Codex e pelo Oh My Pi) ou [`STORE_ORIGIN`].
    pub origin: String,
    #[serde(default)]
    pub place: SkillPlace,
    /// O plugin ou o projeto, quando a pasta é de um deles.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place_name: Option<String>,
    /// A pasta da skill na CLI.
    pub path: String,
    /// [`tree_hash`] da cópia logo depois de importar.
    pub hash: String,
    #[ts(type = "string")]
    pub imported_at: DateTime<Utc>,
    /// Por que a loja tirou esta skill do ar. Bloqueada, ela não chega a nenhum agent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blocked: Option<String>,
}

impl SkillSource {
    /// Se a skill é o item `item` do pacote `package` da loja.
    pub fn is_from_store(&self, package: &str, item: &str) -> bool {
        self.origin == STORE_ORIGIN && self.place_name.as_deref() == Some(package) && self.path == item
    }
}

/// A pasta da CLI de onde a skill veio, comparada com a cópia da biblioteca.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "core.ts")]
pub enum Upstream {
    /// Igual ao que foi importado.
    Same,
    /// Mudou depois da importação: dá para atualizar.
    Changed,
    /// A pasta não existe mais (ou não dá para ler).
    Missing,
}

/// Uma candidata comparada com a biblioteca.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "core.ts")]
pub enum CandidateStatus {
    /// Não há skill com esse nome na biblioteca.
    #[default]
    New,
    /// A biblioteca já tem uma skill com esse nome e o mesmo conteúdo, venha de onde vier.
    Same,
    /// A skill da biblioteca veio desta pasta, não foi editada, e a pasta mudou: importar atualiza.
    Updated,
    /// O nome existe na biblioteca com outro conteúdo (outra origem, criada ou editada no agent-vision).
    Different,
}

/// Uma skill achada na pasta de uma CLI, que pode ser importada.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct SkillCandidate {
    /// De onde veio: `claude`, `codex`, `omp` ou `agents`.
    pub origin: String,
    #[serde(default)]
    pub place: SkillPlace,
    /// O plugin ou o projeto, quando a pasta é de um deles.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place_name: Option<String>,
    pub name: String,
    #[serde(default)]
    pub description: String,
    /// Pasta da skill na CLI.
    pub path: String,
    /// Arquivos além do `SKILL.md`.
    #[serde(default)]
    pub files: usize,
    /// [`tree_hash`] da pasta; duas candidatas com o mesmo hash são a mesma skill.
    #[serde(default)]
    pub hash: String,
    #[serde(default)]
    pub status: CandidateStatus,
    /// De onde veio a skill de mesmo nome que já está na biblioteca (vazio: criada no agent-vision).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub library_source: Option<SkillSource>,
    /// A skill de mesmo nome na biblioteca foi editada depois de importada.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub library_edited: bool,
    /// Por que a pasta não pode ser importada (passa dos tetos, não dá para ler).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Uma pasta de skills de uma CLI, para procurar candidatas.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkillRoot {
    pub origin: &'static str,
    pub place: SkillPlace,
    pub place_name: Option<String>,
    pub dir: PathBuf,
}

impl SkillRoot {
    pub fn user(origin: &'static str, dir: PathBuf) -> Self {
        Self { origin, place: SkillPlace::User, place_name: None, dir }
    }
}

/// Teto do `installed_plugins.json` do Claude Code.
const MAX_PLUGINS_FILE: u64 = 1024 * 1024;

/// As pastas `skills` dos plugins instalados no Claude Code (`<conta>/plugins/installed_plugins.json`,
/// `installPath` de cada instalação). Só lê; caminho que não é absoluto fica de fora.
pub fn claude_plugin_roots(claude_home: &Path) -> Vec<SkillRoot> {
    let Ok(text) = read_text(&claude_home.join("plugins").join("installed_plugins.json"), MAX_PLUGINS_FILE) else {
        return Vec::new();
    };
    let Ok(doc) = serde_json::from_str::<serde_json::Value>(&text) else { return Vec::new() };
    let Some(plugins) = doc["plugins"].as_object() else { return Vec::new() };
    let mut out: Vec<SkillRoot> = Vec::new();
    for (id, installs) in plugins {
        let plugin = id.split('@').next().unwrap_or(id).to_owned();
        for install in installs.as_array().into_iter().flatten() {
            let Some(path) = install["installPath"].as_str().map(Path::new).filter(|p| p.is_absolute()) else { continue };
            let dir = path.join("skills");
            if !out.iter().any(|r| r.dir == dir) {
                out.push(SkillRoot { origin: "claude", place: SkillPlace::Plugin, place_name: Some(plugin.clone()), dir });
            }
        }
    }
    out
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
    let rules = crate::connections::NameList { max: 64, too_many: "skills", invalid: "nome de skill inválido", valid: valid_name };
    rules.check(names, what, |name| name.trim().to_owned())
}

/// Recusa o `SKILL.md` vazio ou grande demais.
pub fn check_content(content: &str) -> anyhow::Result<()> {
    anyhow::ensure!(content.len() as u64 <= MAX_SKILL_BYTES, "o SKILL.md passa de {MAX_SKILL_BYTES} bytes");
    anyhow::ensure!(!content.trim().is_empty(), "o SKILL.md não pode ficar vazio");
    Ok(())
}

/// A descrição do cabeçalho do `SKILL.md` (`description:` entre as linhas `---`), sem as aspas do YAML.
pub fn description_of(text: &str) -> String {
    let mut lines = text.trim_start_matches('\u{feff}').lines();
    if lines.next().map(str::trim) != Some("---") {
        return String::new();
    }
    let mut description = String::new();
    let (mut in_description, mut block) = (false, false);
    for line in lines {
        if line.trim() == "---" {
            break;
        }
        if let Some(value) = line.strip_prefix("description:") {
            let value = value.trim();
            // Bloco (`|`, `>`, `>-`, `|2+`) ou texto simples que continua nas linhas recuadas seguintes.
            in_description = true;
            block = value.strip_prefix(['|', '>']).is_some_and(|rest| rest.chars().all(|c| matches!(c, '+' | '-') || c.is_ascii_digit()));
            description = if block { String::new() } else { value.to_owned() };
            continue;
        }
        if in_description {
            // Linha em branco dentro do bloco (entre parágrafos) não encerra a descrição.
            if line.trim().is_empty() {
                continue;
            }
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
    let description = if block { description } else { unquote(description) };
    description.chars().take(MAX_DESCRIPTION).collect()
}

/// Tira as aspas que abrem e fecham um valor do YAML e desfaz o escape das de dentro. A aspa que só está no fim é do texto.
fn unquote(text: String) -> String {
    let inner = |quote: char| text.strip_prefix(quote).and_then(|t| t.strip_suffix(quote));
    if let Some(inner) = inner('"') {
        // Os escapes das aspas duplas do YAML (`\"`, `\n`, `\u00e7`) são os do JSON; com outro, só as aspas são desfeitas.
        return serde_json::from_str(&text).unwrap_or_else(|_| inner.replace("\\\"", "\""));
    }
    inner('\'').map(|t| t.replace("''", "'")).unwrap_or(text)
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
                source: None,
                edited: false,
                upstream: None,
                presets: Vec::new(),
                projects: Vec::new(),
                workspaces: Vec::new(),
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
        check_content(content)?;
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

    /// Troca o nome (a pasta) de uma skill. O nome novo não pode existir.
    pub fn rename(&self, from: &str, to: &str) -> anyhow::Result<()> {
        let source = self.skill_dir(from)?;
        let target = self.skill_dir(to)?;
        anyhow::ensure!(source.join("SKILL.md").is_file(), "skill não encontrada: {from}");
        anyhow::ensure!(!target.exists(), "já existe uma skill chamada {to}");
        std::fs::rename(source, target)?;
        Ok(())
    }

    /// [`tree_hash`] da skill da biblioteca.
    pub fn hash(&self, name: &str) -> anyhow::Result<String> {
        tree_hash(&self.skill_dir(name)?)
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
        self.swap(staging, &target)
    }

    /// Põe a pasta pronta `staged` no lugar de `target`. A anterior só some depois que a nova está no lugar.
    fn swap(&self, staged: PathBuf, target: &Path) -> anyhow::Result<()> {
        let old = target.exists().then(|| self.dir.join(format!(".fora-{}", uuid::Uuid::new_v4())));
        let moved = old.as_ref().map_or(Ok(()), |old| std::fs::rename(target, old));
        if let Err(e) = moved.and_then(|()| std::fs::rename(&staged, target)) {
            if let Some(old) = old.filter(|old| old.exists()) {
                let _ = std::fs::rename(old, target);
            }
            let _ = std::fs::remove_dir_all(staged);
            return Err(e.into());
        }
        if let Some(old) = old {
            let _ = std::fs::remove_dir_all(old);
        }
        Ok(())
    }

    /// Troca a skill inteira por estes arquivos, de uma vez.
    pub fn put(&self, name: &str, files: &std::collections::BTreeMap<String, String>) -> anyhow::Result<()> {
        let target = self.skill_dir(name)?;
        std::fs::create_dir_all(&self.dir)?;
        let staging = tempfile::Builder::new().prefix(".import-").tempdir_in(&self.dir)?;
        for (path, text) in files {
            let rel = safe_relative(path).ok_or_else(|| anyhow::anyhow!("caminho inválido: {path:?}"))?;
            let file = staging.path().join(rel);
            std::fs::create_dir_all(file.parent().unwrap_or(staging.path()))?;
            std::fs::write(file, text)?;
        }
        self.swap(staging.keep(), &target)
    }

    /// Todos os arquivos da skill, pelo caminho. Um que não dá para ler fica com o motivo no lugar do texto.
    pub fn texts(&self, name: &str) -> anyhow::Result<std::collections::BTreeMap<String, String>> {
        let dir = self.skill_dir(name)?;
        let mut out = std::collections::BTreeMap::from([("SKILL.md".to_owned(), self.read(name)?)]);
        for path in list_files(&dir) {
            let text = self.read_file(name, &path).unwrap_or_else(|e| format!("({e})"));
            out.insert(path, text);
        }
        Ok(out)
    }

    /// As skills das pastas `roots`, comparadas com a biblioteca. `sources` diz de onde veio cada skill
    /// importada (nome → origem).
    pub fn candidates(&self, roots: &[SkillRoot], sources: &std::collections::BTreeMap<String, SkillSource>) -> Vec<SkillCandidate> {
        let mut library: std::collections::HashMap<String, Option<String>> = std::collections::HashMap::new();
        let mut out = Vec::new();
        for root in roots {
            let Ok(entries) = std::fs::read_dir(&root.dir) else { continue };
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                let path = entry.path();
                // As que o próprio agent-vision instala nas CLIs não viram skill das tarefas.
                if crate::cli_skill::reserved(&name) || !valid_name(&name) || !path.join("SKILL.md").is_file() {
                    continue;
                }
                let description = read_text(&path.join("SKILL.md"), MAX_SKILL_BYTES).map(|t| description_of(&t)).unwrap_or_default();
                let (hash, error) = match tree_hash(&path) {
                    Ok(hash) => (hash, None),
                    Err(e) => (String::new(), Some(e.to_string())),
                };
                let path = path.display().to_string();
                let current = library
                    .entry(name.clone())
                    .or_insert_with(|| self.exists(&name).then(|| self.hash(&name).unwrap_or_default()))
                    .clone();
                let source = sources.get(&name).filter(|_| current.is_some()).cloned();
                let edited = matches!((&source, &current), (Some(s), Some(h)) if &s.hash != h);
                let status = match &current {
                    None => CandidateStatus::New,
                    Some(h) if !hash.is_empty() && *h == hash => CandidateStatus::Same,
                    Some(_) if source.as_ref().is_some_and(|s| s.path == path) && !edited => CandidateStatus::Updated,
                    Some(_) => CandidateStatus::Different,
                };
                out.push(SkillCandidate {
                    origin: root.origin.to_owned(),
                    place: root.place,
                    place_name: root.place_name.clone(),
                    files: list_files(Path::new(&path)).len(),
                    name,
                    description,
                    path,
                    hash,
                    status,
                    library_source: source,
                    library_edited: edited,
                    error,
                });
            }
        }
        out.sort_by(|a, b| (&a.origin, a.place as u8, &a.place_name, &a.name).cmp(&(&b.origin, b.place as u8, &b.place_name, &b.name)));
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

/// Fica fora da skill: o que começa por `.` (`.git`, `.DS_Store`), menos `.gitkeep`.
fn is_hidden(name: &std::ffi::OsStr) -> bool {
    name.to_string_lossy().starts_with('.') && name != ".gitkeep"
}

/// Os arquivos de uma skill (sem o `SKILL.md` e os que a importação não copia), relativos, sem seguir links.
fn list_files(dir: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(current) = stack.pop() {
        // O `break` lá embaixo só sai desta pasta: sem isto, cada pasta ainda na pilha passaria do teto.
        if out.len() >= MAX_LISTED {
            break;
        }
        let Ok(entries) = std::fs::read_dir(&current) else { continue };
        for entry in entries.flatten() {
            let Ok(kind) = entry.file_type() else { continue };
            if is_hidden(&entry.file_name()) {
                continue;
            }
            let path = entry.path();
            if kind.is_dir() {
                stack.push(path);
            } else if kind.is_file()
                && let Ok(rel) = path.strip_prefix(dir)
            {
                // Com `/` também no Windows: o app e a importação escrevem assim (`refs/guia.md`).
                let rel = crate::paths::to_slash(rel);
                if rel != "SKILL.md" {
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

/// Os arquivos que a importação copia de `source`, com o caminho relativo, em ordem: sem links simbólicos,
/// sem o que começa por `.` (menos `.gitkeep`) e com os tetos da importação.
fn tree_files(source: &Path) -> anyhow::Result<Vec<(String, PathBuf)>> {
    let mut out = Vec::new();
    let mut bytes = 0u64;
    let mut stack = vec![source.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir)? {
            let entry = entry?;
            let kind = entry.file_type()?;
            let name = entry.file_name();
            if is_hidden(&name) {
                continue;
            }
            // Sem ele a cópia não seria uma skill.
            anyhow::ensure!(!(kind.is_symlink() && dir == source && name == "SKILL.md"), "o SKILL.md é um link simbólico, e a importação não segue links");
            if kind.is_dir() {
                stack.push(entry.path());
            } else if kind.is_file() {
                bytes += entry.metadata()?.len();
                anyhow::ensure!(out.len() < MAX_IMPORT_FILES, "a skill passa de {MAX_IMPORT_FILES} arquivos");
                anyhow::ensure!(bytes <= MAX_IMPORT_BYTES, "a skill passa de {} MiB", MAX_IMPORT_BYTES / 1024 / 1024);
                // Com `/` também no Windows: o hash da skill sai igual nos dois sistemas.
                let rel = crate::paths::to_slash(entry.path().strip_prefix(source)?);
                out.push((rel, entry.path()));
            }
            // Links simbólicos ficam de fora: poderiam apontar para fora da skill.
        }
    }
    out.sort();
    Ok(out)
}

/// O hash (SHA-256, em hexadecimal) do conteúdo da skill na pasta `dir`: os mesmos arquivos que a
/// importação copia, com o caminho de cada um.
pub fn tree_hash(dir: &Path) -> anyhow::Result<String> {
    let mut hasher = Sha256::new();
    for (rel, path) in tree_files(dir)? {
        let bytes = std::fs::read(path)?;
        hasher.update(rel.as_bytes());
        hasher.update([0]);
        hasher.update((bytes.len() as u64).to_le_bytes());
        hasher.update(&bytes);
    }
    Ok(hasher.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// Copia `source` para `target` (nova), sem links simbólicos, com os tetos da importação.
fn copy_tree(source: &Path, target: &Path) -> anyhow::Result<()> {
    std::fs::create_dir_all(target)?;
    for (rel, path) in tree_files(source)? {
        let dest = target.join(rel);
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::copy(path, dest)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn descricao_em_bloco_com_paragrafos() {
        let text = "---\nname: x\ndescription: |\n  Para A.\n\n  Para B.\nlicense: MIT\n---\ncorpo";
        assert_eq!(super::description_of(text), "Para A. Para B.");
    }

    use super::*;

    const SKILL: &str = "---\nname: revisar\ndescription: Revisa o diff\n  com cuidado.\n---\n\n# Revisar\nPasso 1.\n";

    #[test]
    fn le_a_descricao_do_cabecalho() {
        assert_eq!(description_of("---\nname: x\ndescription: \"Faz X.\"\n---\ncorpo"), "Faz X.");
        assert_eq!(description_of("---\ndescription: >-\n  linha um\n  linha dois\nname: x\n---"), "linha um linha dois");
        assert_eq!(description_of("# sem cabeçalho\ndescription: não"), "");
        for (value, expected) in [
            (r#"Use quando disserem "revise""#, r#"Use quando disserem "revise""#),
            (r#""Use quando disserem \"revise\"""#, r#"Use quando disserem "revise""#),
            (r#""Fun\u00e7\u00e3o \"x\"""#, "Função \"x\""),
            (r#""Pasta C:\qualquer""#, r"Pasta C:\qualquer"),
            ("'It''s'", "It's"),
            ("\"linha um\n  linha dois\"", "linha um linha dois"),
            (">+\n  \"a\" e b", "\"a\" e b"),
        ] {
            assert_eq!(description_of(&format!("---\ndescription: {value}\nname: x\n---\n")), expected);
        }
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
        av_fake_cli::symlink(&dir.path().join("segredo.txt"), &dir.path().join("skills/revisar/link.txt"));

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
        av_fake_cli::symlink(Path::new("/etc/passwd"), &cli.join("revisar/fora"));
        std::fs::create_dir_all(cli.join("sem-skill")).unwrap();
        let library = SkillLibrary::new(dir.path().join("skills"));

        let roots = [SkillRoot::user("claude", cli.clone())];
        let none = Default::default();
        let found = library.candidates(&roots, &none);
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].name.as_str(), found[0].status, found[0].files), ("revisar", CandidateStatus::New, 1));
        library.import_dir(&cli.join("revisar"), "revisar").unwrap();
        assert_eq!(library.list().unwrap()[0].files, ["scripts/rodar.sh"]);
        assert!(!dir.path().join("skills/revisar/fora").exists());
        // O link ficou de fora da cópia e do hash: a cópia é igual à pasta da CLI.
        assert_eq!(library.hash("revisar").unwrap(), found[0].hash);
        assert_eq!(library.candidates(&roots, &none)[0].status, CandidateStatus::Same);

        // Grande demais: aparece com o motivo, sem hash.
        std::fs::write(cli.join("revisar/grande.bin"), vec![0u8; MAX_IMPORT_BYTES as usize + 1]).unwrap();
        let found = library.candidates(&roots, &none);
        assert!(found[0].hash.is_empty() && found[0].error.as_deref().is_some_and(|e| e.contains("MiB")), "{:?}", found[0].error);
    }

    #[test]
    fn skill_md_que_e_link_e_recusado_e_nao_apaga_a_da_biblioteca() {
        let dir = tempfile::tempdir().unwrap();
        let cli = dir.path().join("cli-skills");
        std::fs::create_dir_all(cli.join("revisar")).unwrap();
        std::fs::write(dir.path().join("real.md"), SKILL).unwrap();
        av_fake_cli::symlink(&dir.path().join("real.md"), &cli.join("revisar/SKILL.md"));
        let library = SkillLibrary::new(dir.path().join("skills"));
        library.write("revisar", SKILL).unwrap();
        assert!(library.import_dir(&cli.join("revisar"), "revisar").is_err());
        assert_eq!(library.read("revisar").unwrap(), SKILL);
        let found = library.candidates(&[SkillRoot::user("claude", cli)], &Default::default());
        assert!(found[0].error.as_deref().is_some_and(|e| e.contains("link simbólico")), "{:?}", found[0].error);
    }

    #[test]
    fn lista_so_os_arquivos_que_a_importacao_copia() {
        let dir = tempfile::tempdir().unwrap();
        let skill = dir.path().join("revisar");
        for path in ["refs/.git/objects/aa", "refs/.DS_Store", "refs/guia.md", "SKILL.md"] {
            let file = skill.join(path);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, SKILL).unwrap();
        }
        assert_eq!(list_files(&skill), ["refs/guia.md"]);
    }

    #[test]
    fn compara_a_candidata_com_a_biblioteca() {
        let dir = tempfile::tempdir().unwrap();
        let claude = dir.path().join("claude");
        let agents = dir.path().join("agents");
        for root in [&claude, &agents] {
            std::fs::create_dir_all(root.join("revisar")).unwrap();
            std::fs::write(root.join("revisar/SKILL.md"), SKILL).unwrap();
        }
        let library = SkillLibrary::new(dir.path().join("skills"));
        library.import_dir(&claude.join("revisar"), "revisar").unwrap();
        let source = SkillSource {
            origin: "claude".into(),
            place: SkillPlace::User,
            place_name: None,
            path: claude.join("revisar").display().to_string(),
            hash: library.hash("revisar").unwrap(),
            imported_at: Utc::now(),
            blocked: None,
        };
        let sources = [("revisar".to_owned(), source)].into_iter().collect();
        let roots = [SkillRoot::user("agents", agents.clone()), SkillRoot::user("claude", claude.clone())];
        let status = |library: &SkillLibrary| library.candidates(&roots, &sources).iter().map(|c| (c.origin.clone(), c.status)).collect::<Vec<_>>();

        // Igual nas duas pastas: as duas aparecem como já na biblioteca, com a origem da cópia.
        let found = library.candidates(&roots, &sources);
        assert_eq!(found[0].hash, found[1].hash);
        assert_eq!(found[0].library_source.as_ref().map(|s| s.origin.as_str()), Some("claude"));
        assert_eq!(status(&library), [("agents".into(), CandidateStatus::Same), ("claude".into(), CandidateStatus::Same)]);

        // A CLI de onde veio mudou: dá para atualizar dela; da outra pasta, é outro conteúdo.
        std::fs::write(claude.join("revisar/SKILL.md"), format!("{SKILL}Passo 2.\n")).unwrap();
        assert_eq!(status(&library), [("agents".into(), CandidateStatus::Same), ("claude".into(), CandidateStatus::Updated)]);

        // Editada na biblioteca: atualizar trocaria a edição, então é outro conteúdo.
        library.write("revisar", "---\ndescription: minha\n---\n").unwrap();
        let found = library.candidates(&roots, &sources);
        assert!(found.iter().all(|c| c.status == CandidateStatus::Different && c.library_edited));
    }

    #[test]
    fn acha_as_skills_dos_plugins_do_claude() {
        let dir = tempfile::tempdir().unwrap();
        let install = dir.path().join("cache/mkt/revisor/1.0.0");
        std::fs::create_dir_all(dir.path().join("plugins")).unwrap();
        let doc = serde_json::json!({ "version": 2, "plugins": {
            "revisor@mkt": [{ "scope": "user", "installPath": install }],
            "torto@mkt": [{ "installPath": "relativo/x" }],
        }});
        std::fs::write(dir.path().join("plugins/installed_plugins.json"), doc.to_string()).unwrap();
        let roots = claude_plugin_roots(dir.path());
        assert_eq!(roots.len(), 1);
        assert_eq!((roots[0].place, roots[0].place_name.as_deref()), (SkillPlace::Plugin, Some("revisor")));
        assert_eq!(roots[0].dir, install.join("skills"));
        assert!(claude_plugin_roots(&dir.path().join("nada")).is_empty());
    }

    #[test]
    fn renomeia_sem_trocar_outra() {
        let dir = tempfile::tempdir().unwrap();
        let library = SkillLibrary::new(dir.path().join("skills"));
        library.write("revisar", SKILL).unwrap();
        library.write("outra", SKILL).unwrap();
        assert!(library.rename("revisar", "outra").is_err());
        assert!(library.rename("revisar", "../fora").is_err());
        library.rename("revisar", "revisar-pr").unwrap();
        assert!(library.exists("revisar-pr") && !library.exists("revisar"));
    }
}
