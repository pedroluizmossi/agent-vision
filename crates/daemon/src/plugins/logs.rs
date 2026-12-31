//! Log de cada plugin: as últimas [`MEMORY_LINES`] linhas na memória (o que `GET /api/plugins/{id}/logs`
//! devolve) e um arquivo com teto, `<pasta do banco>/plugin-logs/<id>.log`.
//!
//! O arquivo fica **fora** da pasta do plugin de propósito: a única pasta em que o plugin grava é
//! `<plugin>/data`, e ele não pode apagar nem reescrever o próprio log. Passando de [`FILE_MAX_BYTES`],
//! o arquivo vira `<id>.log.1` (o anterior é apagado) e um novo começa. Banco em memória (testes): só a
//! memória.
//!
//! O arquivo fica aberto entre as linhas, com o tamanho contado na memória: só ao bater o teto ele é
//! fechado, girado e aberto de novo. Uma falha de escrita fecha o arquivo, e a próxima linha o reabre.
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
    secrets: Mutex<Vec<String>>,
    lines: Mutex<VecDeque<LogLine>>,
    file: Option<Mutex<LogFile>>,
}

/// O arquivo de log aberto e o tamanho dele.
struct LogFile {
    path: PathBuf,
    open: Option<(std::fs::File, u64)>,
}

impl LogFile {
    fn write(&mut self, entry: &LogLine) {
        if self.open.is_none() {
            self.open = open_file(&self.path);
        }
        // Bateu o teto (nesta execução ou numa anterior): gira e começa outro.
        if self.open.as_ref().is_some_and(|(_, size)| *size >= FILE_MAX_BYTES) {
            self.open = None;
            let _ = std::fs::rename(&self.path, self.path.with_extension("log.1"));
            self.open = open_file(&self.path);
        }
        let Some((file, size)) = &mut self.open else { return };
        let level = entry.level.as_deref().map(|l| format!(" {l}")).unwrap_or_default();
        let line = format!("{} [{}]{level} {}\n", entry.at.to_rfc3339(), entry.stream, entry.line);
        match file.write_all(line.as_bytes()) {
            Ok(()) => *size += line.len() as u64,
            Err(_) => self.open = None,
        }
    }
}

/// Abre (ou cria, com modo 0600) o arquivo para acrescentar; devolve com o tamanho atual.
fn open_file(path: &Path) -> Option<(std::fs::File, u64)> {
    let mut options = std::fs::OpenOptions::new();
    options.create(true).append(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let file = options.open(path).ok()?;
    let size = file.metadata().ok()?.len();
    Some((file, size))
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
            Some(Mutex::new(LogFile { path: dir.join(format!("{id}.log")), open: None }))
        });
        Self { secrets: Mutex::default(), lines: Mutex::new(VecDeque::new()), file }
    }

    pub fn protect(&self, values: Vec<String>) {
        // Uma credencial vazia (variável definida sem valor) trocaria o "nada" entre cada caractere.
        let mut values: Vec<String> = values.into_iter().filter(|v| !v.is_empty()).collect();
        // Do maior para o menor: trocada antes, a credencial que é o começo de outra deixaria o resto dela à mostra.
        values.sort_by_key(|v| std::cmp::Reverse(v.len()));
        *self.secrets.lock().unwrap() = values;
    }

    pub fn redact(&self, text: &str) -> String {
        let mut safe = text.to_owned();
        for secret in self.secrets.lock().unwrap().iter() {
            safe = safe.replace(secret, "…");
        }
        safe
    }

    /// Acrescenta uma linha. `stream`: `stdout`, `stderr`, `plugin` (método `log`) ou `host`.
    pub fn push(&self, stream: &str, level: Option<&str>, text: &str) {
        let line = clean(&self.redact(text));
        let level = level.map(clean_level);
        let entry = LogLine { at: Utc::now(), stream: stream.to_owned(), level, line };
        if let Some(file) = &self.file {
            file.lock().unwrap().write(&entry);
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

#[cfg(test)]
mod tests {

    #[test]
    fn credencial_vazia_nao_estraga_o_log() {
        let log = PluginLog::new(None, "x");
        log.protect(vec![String::new(), "segredo".into()]);
        assert_eq!(log.redact("abc segredo"), "abc …");
    }

    #[test]
    fn credencial_que_comeca_outra_nao_deixa_o_resto_a_mostra() {
        let log = PluginLog::new(None, "x");
        log.protect(vec!["chave".into(), "chave-longa".into()]);
        assert_eq!(log.redact("a=chave b=chave-longa"), "a=… b=…");
    }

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
