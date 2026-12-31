//! Lê os arquivos de log de volta em registros, para a aba Sistema (`GET /api/logs`) e o `av daemon logs`.
//!
//! - **Só o fim de cada arquivo** ([`TAIL_BYTES`]): o começo de um arquivo grande não vale a memória. Se ele não basta, segue nos anteriores.
//! - **Uma linha sem data é a continuação da de cima** (o rastro de um pânico).
//! - **Registros iguais e seguidos viram um, com a conta:** o Chromium repete o mesmo aviso milhares de vezes.

use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use super::{CEF, FILES, KEEP, file_in, older};

const TAIL_BYTES: u64 = 2 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    Trace,
    Debug,
    Info,
    Warn,
    Error,
}

impl Level {
    fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "TRACE" => Self::Trace,
            // O `VERBOSE1` em diante é do Chromium.
            _ if text == "DEBUG" || text.starts_with("VERBOSE") => Self::Debug,
            "INFO" => Self::Info,
            "WARN" | "WARNING" => Self::Warn,
            "ERROR" | "FATAL" => Self::Error,
            _ => return None,
        })
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Trace => "trace",
            Self::Debug => "debug",
            Self::Info => "info",
            Self::Warn => "warn",
            Self::Error => "error",
        }
    }
}

impl std::str::FromStr for Level {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        Self::parse(&text.to_ascii_uppercase()).ok_or_else(|| "use error, warn, info, debug ou trace".into())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Entry {
    /// O Chromium não grava o ano: os registros dele saem sem data.
    pub at: Option<DateTime<Utc>>,
    pub level: Level,
    /// O módulo que escreveu (ou o arquivo-fonte, no `cef.log`).
    pub target: String,
    pub text: String,
    /// Quantos iguais e seguidos este representa. A data é a do último.
    pub count: u32,
}

/// O que interessa do arquivo.
#[derive(Debug, Clone)]
pub struct Filter {
    /// Deste nível para cima.
    pub level: Level,
    /// Trecho procurado no módulo e no texto, sem diferenciar maiúsculas. Vazio: tudo.
    pub text: String,
    pub limit: usize,
}

impl Filter {
    pub fn accepts(&self, entry: &Entry) -> bool {
        let words = self.text.trim().to_lowercase();
        entry.level >= self.level && (words.is_empty() || entry.text.to_lowercase().contains(&words) || entry.target.to_lowercase().contains(&words))
    }
}

/// Um arquivo da pasta dos logs.
#[derive(Debug, Clone, Serialize)]
pub struct LogFile {
    pub name: &'static str,
    pub bytes: u64,
    pub modified_at: Option<DateTime<Utc>>,
}

pub fn files(dir: &Path) -> Vec<LogFile> {
    let read = |name: &'static str| {
        let meta = std::fs::metadata(file_in(dir, name)).ok()?;
        Some(LogFile { name, bytes: meta.len(), modified_at: meta.modified().ok().map(Into::into) })
    };
    FILES.into_iter().filter_map(read).collect()
}

/// Onde o daemon escreveu por último: `app` se ele é o embutido no app. O `cef` é outra conversa.
pub fn latest(files: &[LogFile]) -> Option<String> {
    files.iter().filter(|file| file.name != CEF).max_by_key(|file| file.modified_at).map(|file| file.name.to_owned())
}

/// Os últimos registros de `path` que o filtro aceita, do mais velho para o mais novo.
pub fn tail(path: &Path, filter: &Filter) -> Vec<Entry> {
    let files: Vec<PathBuf> = std::iter::once(path.to_owned()).chain((1..KEEP).map(|n| older(path, n))).collect();
    let mut found: Vec<Entry> = Vec::new();
    for file in files {
        if found.len() >= filter.limit {
            break;
        }
        let Some(text) = last_bytes(&file, TAIL_BYTES) else { continue };
        let mut entries: Vec<Entry> = parse(&text).into_iter().filter(|e| filter.accepts(e)).collect();
        entries.append(&mut found);
        found = fold(entries);
    }
    let extra = found.len().saturating_sub(filter.limit);
    found.drain(..extra);
    found
}

/// O fim do arquivo, a partir de uma linha inteira.
fn last_bytes(path: &Path, max: u64) -> Option<String> {
    let mut file = std::fs::File::open(path).ok()?;
    let size = file.metadata().ok()?.len();
    let start = size.saturating_sub(max);
    file.seek(SeekFrom::Start(start)).ok()?;
    let mut bytes = Vec::new();
    // Com teto: o arquivo pode crescer durante a leitura.
    file.take(max).read_to_end(&mut bytes).ok()?;
    let text = String::from_utf8_lossy(&bytes);
    Some(if start == 0 { text.into_owned() } else { text.split_once('\n').map(|(_, rest)| rest.to_owned()).unwrap_or_default() })
}

/// Os registros de um texto. As linhas antes do primeiro cabeçalho não têm dono e ficam de fora.
pub fn parse(text: &str) -> Vec<Entry> {
    let mut out: Vec<Entry> = Vec::new();
    for line in text.lines() {
        if let Some(entry) = header(line).or_else(|| chromium(line)) {
            out.push(entry);
        } else if let Some(last) = out.last_mut() {
            last.text.push('\n');
            last.text.push_str(line);
        }
    }
    out
}

/// `2026-12-31T15:18:14.151447Z  WARN av_core::manager: texto`.
fn header(line: &str) -> Option<Entry> {
    let (at, rest) = line.split_once(' ')?;
    let at = DateTime::parse_from_rfc3339(at).ok()?.with_timezone(&Utc);
    let (level, rest) = rest.trim_start().split_once(' ')?;
    let (target, text) = rest.split_once(": ").unwrap_or((rest.trim_end_matches(':'), ""));
    Some(Entry { at: Some(at), level: Level::parse(level)?, target: target.to_owned(), text: text.to_owned(), count: 1 })
}

/// `[1234:5678:1231/151814.151447:WARNING:gpu/tile_manager.cc:123] texto`, com ou sem os números do processo.
fn chromium(line: &str) -> Option<Entry> {
    let (head, text) = line.strip_prefix('[')?.split_once(']')?;
    let mut parts = head.split(':');
    let level = parts.by_ref().find_map(Level::parse)?;
    let target = parts.collect::<Vec<_>>().join(":");
    Some(Entry { at: None, level, target, text: text.trim_start().to_owned(), count: 1 })
}

fn fold(entries: Vec<Entry>) -> Vec<Entry> {
    let mut out: Vec<Entry> = Vec::with_capacity(entries.len());
    for entry in entries {
        match out.last_mut() {
            Some(last) if (last.level, &last.target, &last.text) == (entry.level, &entry.target, &entry.text) => {
                last.count += entry.count;
                last.at = entry.at;
            }
            _ => out.push(entry),
        }
    }
    out
}

/// Acompanha um arquivo que cresce, também depois de ele girar (`av daemon logs -f`).
pub struct Follow {
    path: PathBuf,
    at: u64,
}

impl Follow {
    /// A partir do fim de agora.
    pub fn from_end(path: &Path) -> Self {
        Self { path: path.to_owned(), at: std::fs::metadata(path).map_or(0, |m| m.len()) }
    }

    /// Os registros inteiros que chegaram desde a última leitura.
    pub fn read_new(&mut self) -> Vec<Entry> {
        let Ok(mut file) = std::fs::File::open(&self.path) else { return Vec::new() };
        let size = file.metadata().map_or(0, |m| m.len());
        if size < self.at {
            // Girou: o arquivo é outro.
            self.at = 0;
        }
        let mut bytes = Vec::new();
        if file.seek(SeekFrom::Start(self.at)).is_err() || file.take(TAIL_BYTES).read_to_end(&mut bytes).is_err() {
            return Vec::new();
        }
        // Uma linha pela metade espera a próxima leitura.
        let whole = bytes.iter().rposition(|b| *b == b'\n').map_or(0, |end| end + 1);
        self.at += whole as u64;
        parse(&String::from_utf8_lossy(&bytes[..whole]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOG: &str = "resto de uma linha cortada\n\
        2026-12-31T15:18:14.151447Z  INFO av_core::manager::presets: 4 preset(s) criados\n\
        2026-12-31T15:18:15.000000Z  WARN av_core::manager::runner: a tarefa falhou: rede task=57b6\n\
        2026-12-31T15:18:16.000000Z ERROR av_daemon::logging: pânico: índice fora\n   0: std::backtrace\n   1: av_core::x\n\
        2026-12-31T15:18:17.000000Z  INFO av_daemon: desligamento pedido pela API\n";

    fn all() -> Filter {
        Filter { level: Level::Trace, text: String::new(), limit: 100 }
    }

    fn write(path: &Path, text: &str) {
        std::fs::write(path, text).unwrap();
    }

    #[test]
    fn le_os_registros_e_junta_o_rastro_do_panico() {
        let entries = parse(LOG);
        assert_eq!(entries.len(), 4);
        assert_eq!((entries[1].level, entries[1].target.as_str()), (Level::Warn, "av_core::manager::runner"));
        assert_eq!(entries[1].text, "a tarefa falhou: rede task=57b6");
        assert!(entries[2].text.ends_with("1: av_core::x"), "{}", entries[2].text);
        assert_eq!(entries[0].at.unwrap().to_rfc3339(), "2026-12-31T15:18:14.151447+00:00");
    }

    #[test]
    fn filtra_por_nivel_texto_e_quantidade() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("daemon.log");
        write(&path, LOG);
        let texts = |filter: Filter| tail(&path, &filter).into_iter().map(|e| e.target).collect::<Vec<_>>();
        assert_eq!(texts(Filter { level: Level::Warn, ..all() }), ["av_core::manager::runner", "av_daemon::logging"]);
        assert_eq!(texts(Filter { text: "REDE".into(), ..all() }), ["av_core::manager::runner"]);
        assert_eq!(texts(Filter { limit: 1, ..all() }), ["av_daemon"], "os mais novos");
        assert!(tail(&dir.path().join("nao-existe.log"), &all()).is_empty());
    }

    #[test]
    fn continua_nos_arquivos_anteriores() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("app.log");
        write(&older(&path, 1), "2026-12-31T10:00:00Z  WARN a: velho\n");
        write(&path, "2026-12-31T11:00:00Z  WARN a: novo\n");
        let texts = |limit| tail(&path, &Filter { limit, ..all() }).into_iter().map(|e| e.text).collect::<Vec<_>>();
        assert_eq!(texts(10), ["velho", "novo"]);
        assert_eq!(texts(1), ["novo"]);
    }

    #[test]
    fn o_aviso_repetido_do_chromium_vira_um_com_a_conta() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("cef.log");
        let line = |second: u32| format!("[4242:4250:1231/1518{second:02}.151447:WARNING:cc/tiles/tile_manager.cc:1] tile memory limits exceeded\n");
        write(&path, &(line(1) + &line(2) + "[1231/151803.1:ERROR:gpu.cc(12)] caiu\n" + &line(4)));
        let entries = tail(&path, &all());
        assert_eq!(entries.iter().map(|e| (e.level, e.count)).collect::<Vec<_>>(), [(Level::Warn, 2), (Level::Error, 1), (Level::Warn, 1)]);
        assert_eq!((entries[0].target.as_str(), entries[0].at), ("cc/tiles/tile_manager.cc:1", None));
        assert_eq!((entries[1].target.as_str(), entries[1].text.as_str()), ("gpu.cc(12)", "caiu"));
    }

    #[test]
    fn segue_so_as_linhas_inteiras_e_o_arquivo_que_girou() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("app.log");
        write(&path, "2026-12-31T10:00:00Z  INFO a: antes de seguir\n");
        let mut follow = Follow::from_end(&path);
        assert!(follow.read_new().is_empty());
        let mut file = std::fs::OpenOptions::new().append(true).open(&path).unwrap();
        std::io::Write::write_all(&mut file, "2026-12-31T10:00:01Z  INFO a: um\n2026-12-31T10:00:02Z  IN".as_bytes()).unwrap();
        assert_eq!(follow.read_new().iter().map(|e| e.text.as_str()).collect::<Vec<_>>(), ["um"]);
        std::io::Write::write_all(&mut file, b"FO a: dois\n").unwrap();
        assert_eq!(follow.read_new().iter().map(|e| e.text.as_str()).collect::<Vec<_>>(), ["dois"]);
        write(&path, "2026-12-31T10:01:00Z  INFO a: outro arquivo\n");
        assert_eq!(follow.read_new().iter().map(|e| e.text.as_str()).collect::<Vec<_>>(), ["outro arquivo"]);
    }
}
