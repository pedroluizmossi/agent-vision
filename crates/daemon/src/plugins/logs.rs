//! Log de cada plugin: as últimas [`MEMORY_LINES`] linhas na memória (o que `GET /api/plugins/{id}/logs`
//! devolve) e um arquivo com teto, `<pasta do banco>/plugin-logs/<id>.log`.
//!
//! O arquivo fica **fora** da pasta do plugin de propósito: a única pasta em que o plugin grava é
//! `<plugin>/data`, e ele não pode apagar nem reescrever o próprio log. Passando de [`FILE_MAX_BYTES`],
//! o arquivo vira `<id>.log.1` (o anterior é apagado) e um novo começa. Banco em memória (testes): só a
//! memória.
//!
//! O texto vem do plugin (stderr, o método `log`) e não é confiável: cada linha é cortada em
//! [`MAX_LINE_CHARS`] caracteres e perde os caracteres de controle.

use std::collections::VecDeque;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use chrono::Utc;

use super::LogLine;

/// Linhas guardadas na memória por plugin.
pub const MEMORY_LINES: usize = 500;
/// Teto do arquivo de log antes de girar.
pub const FILE_MAX_BYTES: u64 = 1024 * 1024;
/// Caracteres de uma linha (o resto é cortado).
pub const MAX_LINE_CHARS: usize = 2000;

pub struct PluginLog {
    lines: Mutex<VecDeque<LogLine>>,
    file: Option<PathBuf>,
}

impl PluginLog {
    /// Log do plugin `id`, com o arquivo em `dir` (criada com modo 0700 se faltar).
    pub fn new(dir: Option<&Path>, id: &str) -> Self {
        let file = dir.and_then(|dir| {
            let mut builder = std::fs::DirBuilder::new();
            builder.recursive(true);
            #[cfg(unix)]
            std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
            builder.create(dir).ok()?;
            Some(dir.join(format!("{id}.log")))
        });
        Self { lines: Mutex::new(VecDeque::new()), file }
    }

    /// Acrescenta uma linha. `stream`: `stdout`, `stderr`, `plugin` (método `log`) ou `host`.
    pub fn push(&self, stream: &str, level: Option<&str>, text: &str) {
        let line = clean(text);
        let level = level.map(clean_level);
        let entry = LogLine { at: Utc::now(), stream: stream.to_owned(), level, line };
        if let Some(path) = &self.file {
            write_file(path, &entry);
        }
        let mut lines = self.lines.lock().unwrap();
        if lines.len() == MEMORY_LINES {
            lines.pop_front();
        }
        lines.push_back(entry);
    }

    /// Aviso do próprio hospedeiro.
    pub fn host(&self, text: &str) {
        self.push("host", None, text);
    }

    pub fn lines(&self) -> Vec<LogLine> {
        self.lines.lock().unwrap().iter().cloned().collect()
    }
}

fn clean(text: &str) -> String {
    let mut out: String =
        text.chars().take(MAX_LINE_CHARS).map(|c| if c.is_control() && c != '\t' { ' ' } else { c }).collect();
    if text.chars().count() > MAX_LINE_CHARS {
        out.push('…');
    }
    out
}

/// Nível de log que o plugin manda: só os conhecidos; o resto vira `info`.
fn clean_level(level: &str) -> String {
    match level {
        "debug" | "info" | "warn" | "error" => level.to_owned(),
        _ => "info".to_owned(),
    }
}

fn write_file(path: &Path, entry: &LogLine) {
    if std::fs::metadata(path).is_ok_and(|m| m.len() >= FILE_MAX_BYTES) {
        let _ = std::fs::rename(path, path.with_extension("log.1"));
    }
    let mut options = std::fs::OpenOptions::new();
    options.create(true).append(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    if let Ok(mut file) = options.open(path) {
        let level = entry.level.as_deref().map(|l| format!(" {l}")).unwrap_or_default();
        let _ = writeln!(file, "{} [{}]{level} {}", entry.at.to_rfc3339(), entry.stream, entry.line);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guarda_as_ultimas_linhas_e_gira_o_arquivo() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("plugin-logs");
        let log = PluginLog::new(Some(&dir), "fluxo");
        for i in 0..MEMORY_LINES + 5 {
            log.push("stderr", None, &format!("linha {i}\u{1b}[31m"));
        }
        let lines = log.lines();
        assert_eq!(lines.len(), MEMORY_LINES);
        assert_eq!(lines[0].line, "linha 5 [31m");
        log.push("plugin", Some("estranho"), &"y".repeat(MAX_LINE_CHARS + 10));
        let last = log.lines().pop().unwrap();
        assert_eq!(last.level.as_deref(), Some("info"));
        assert_eq!(last.line.chars().count(), MAX_LINE_CHARS + 1);

        // Gira ao passar do teto.
        let file = dir.join("fluxo.log");
        let grande = "z".repeat(MAX_LINE_CHARS);
        while std::fs::metadata(&file).unwrap().len() < FILE_MAX_BYTES {
            log.push("stdout", None, &grande);
        }
        log.push("stdout", None, "depois");
        assert!(dir.join("fluxo.log.1").is_file());
        assert!(std::fs::metadata(&file).unwrap().len() < 10_000);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&dir).unwrap().permissions().mode() & 0o777, 0o700);
        }
    }
}
