//! Os arquivos de um plugin instalado, para o usuário ler o código antes de ligar (`GET /api/plugins/{id}/source`).
//!
//! - A mesma pasta que o resumo ([`super::digest`]) cobre: tudo, menos a `data/`. O resumo vai junto, e a tela só aprova o que mostrou.
//! - **Nenhum link é seguido**: ele aparece com o alvo, sem conteúdo. O que não é texto, ou passa do teto, aparece só com o tamanho.

use std::path::Path;

use serde::Serialize;

const MAX_FILES: usize = 300;
const MAX_FILE_BYTES: u64 = 256 * 1024;
const MAX_TOTAL_BYTES: u64 = 2 * 1024 * 1024;

#[derive(Debug, Serialize)]
pub struct Source {
    pub digest: String,
    /// Passou de [`MAX_FILES`]: a lista está cortada.
    pub truncated: bool,
    pub files: Vec<SourceFile>,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct SourceFile {
    /// Relativo à pasta do plugin, com `/`.
    pub path: String,
    pub bytes: u64,
    /// Ausente num binário, num link ou num arquivo grande demais.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
}

pub fn read(dir: &Path) -> Result<Source, String> {
    let digest = super::digest::content_digest(dir)?;
    let mut source = Source { digest, truncated: false, files: Vec::new() };
    let mut left = MAX_TOTAL_BYTES;
    walk(dir, "", &mut source, &mut left)?;
    // O manifesto diz o que o plugin pede e qual programa roda.
    source.files.sort_by_key(|file| file.path != super::manifest::MANIFEST_FILE);
    Ok(source)
}

fn walk(dir: &Path, rel: &str, source: &mut Source, left: &mut u64) -> Result<(), String> {
    let error = |e: std::io::Error| format!("não deu para ler {}: {e}", dir.display());
    let mut entries = std::fs::read_dir(dir).map_err(error)?.collect::<Result<Vec<_>, _>>().map_err(error)?;
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let name = entry.file_name().to_string_lossy().into_owned();
        if rel.is_empty() && name == "data" {
            continue;
        }
        let path = if rel.is_empty() { name } else { format!("{rel}/{name}") };
        // `file_type` e `metadata` da entrada não seguem link.
        let kind = entry.file_type().map_err(error)?;
        if kind.is_dir() {
            walk(&entry.path(), &path, source, left)?;
            continue;
        }
        if source.files.len() >= MAX_FILES {
            source.truncated = true;
            return Ok(());
        }
        let bytes = entry.metadata().map_err(error)?.len();
        let link = kind.is_symlink().then(|| std::fs::read_link(entry.path()).map(|to| to.display().to_string()).unwrap_or_default());
        let mut text = None;
        if kind.is_file() && bytes <= MAX_FILE_BYTES.min(*left) {
            text = std::fs::read(entry.path()).ok().and_then(|content| String::from_utf8(content).ok()).filter(|text| !text.contains('\0'));
            if text.is_some() {
                *left -= bytes;
            }
        }
        source.files.push(SourceFile { path, bytes, text, link });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mostra_o_texto_e_so_o_tamanho_do_resto() {
        let dir = tempfile::tempdir().unwrap();
        for folder in ["data", "bin", "src/data"] {
            std::fs::create_dir_all(dir.path().join(folder)).unwrap();
        }
        let write = |path: &str, content: &[u8]| std::fs::write(dir.path().join(path), content).unwrap();
        write("plugin.toml", b"id = 'x'");
        write("main.ts", "// olá".as_bytes());
        write("bin/plugin", &[0, 159, 146, 150]);
        write("grande.txt", &vec![b'a'; MAX_FILE_BYTES as usize + 1]);
        write("data/estado.json", b"{}");
        write("src/data/a.ts", b"a");
        let source = read(dir.path()).unwrap();
        let seen: Vec<_> = source.files.iter().map(|f| (f.path.as_str(), f.text.as_deref())).collect();
        assert_eq!(seen, [("plugin.toml", Some("id = 'x'")), ("bin/plugin", None), ("grande.txt", None), ("main.ts", Some("// olá")), ("src/data/a.ts", Some("a"))]);
        assert_eq!(source.files[1].bytes, 4);
        assert!(source.digest.starts_with("sha256:") && !source.truncated);
    }

    #[test]
    fn link_aparece_sem_ser_seguido() {
        let dir = tempfile::tempdir().unwrap();
        let fora = tempfile::tempdir().unwrap();
        std::fs::write(fora.path().join("segredo"), "x").unwrap();
        if !av_fake_cli::symlink(&fora.path().join("segredo"), &dir.path().join("atalho")) {
            return;
        }
        let source = read(dir.path()).unwrap();
        assert!(source.files[0].text.is_none() && source.files[0].link.as_ref().unwrap().contains("segredo"));
    }
}
