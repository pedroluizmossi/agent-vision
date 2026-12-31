//! Lê os arquivos de log de volta em registros, para a aba Sistema (`GET /api/logs`) e o `av daemon logs`.
//!
//! - **Do fim para o começo, em blocos** ([`BLOCK`]), até completar o pedido: o que é recente sai logo, e uma busca vai até a
//!   primeira linha do arquivo mais velho.
//! - **Uma linha recuada é a continuação da de cima** (o rastro de um pânico). Um texto de fora com cara de registro não vira um.
//! - **Registros iguais e seguidos viram um, com a conta:** o Chromium repete o mesmo aviso milhares de vezes.

use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use super::{APP, CEF, DAEMON, FILES, KEEP, file_in, older};

const BLOCK: u64 = 1024 * 1024;
/// O recuo que o `safe_line` põe nas linhas de baixo.
const INDENT: &str = "  ";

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

/// Os últimos registros do app e do daemon, juntos pela hora. Com o daemon separado, cada um escreve no próprio arquivo, e quem
/// procura uma falha não tem como saber em qual ela está. O Chromium fica de fora: os registros dele não têm data.
pub fn tail_both(dir: &Path, filter: &Filter) -> Vec<Entry> {
    let mut found = [APP, DAEMON].map(|name| tail(&file_in(dir, name), filter)).concat();
    found.sort_by_key(|entry| entry.at);
    let mut found = fold(found);
    let extra = found.len().saturating_sub(filter.limit);
    found.drain(..extra);
    found
}

/// Os últimos registros de `path` que o filtro aceita, do mais velho para o mais novo.
pub fn tail(path: &Path, filter: &Filter) -> Vec<Entry> {
    let format = Format::of(path);
    let mut found: Vec<Entry> = Vec::new();
    for file in std::iter::once(path.to_owned()).chain((1..KEEP).map(|n| older(path, n))) {
        if found.len() >= filter.limit {
            break;
        }
        // Um arquivo ilegível no meio não esconde os outros.
        let _ = scan(&file, format, filter, &mut found);
    }
    let extra = found.len().saturating_sub(filter.limit);
    found.drain(..extra);
    found
}

/// Põe na frente de `found` os registros de um arquivo, do fim para o começo, até o limite.
fn scan(path: &Path, format: Format, filter: &Filter, found: &mut Vec<Entry>) -> std::io::Result<()> {
    let mut file = std::fs::File::open(path)?;
    let mut end = file.metadata()?.len();
    // As linhas do começo do bloco lido por último, que pertencem a um registro do anterior.
    let mut rest: Vec<u8> = Vec::new();
    while end > 0 && found.len() < filter.limit {
        let start = end.saturating_sub(BLOCK);
        file.seek(SeekFrom::Start(start))?;
        let mut bytes = vec![0; (end - start) as usize];
        file.read_exact(&mut bytes)?;
        bytes.append(&mut rest);
        let cut = if start == 0 { 0 } else { first_entry(&bytes, format) };
        let mut entries = parse(&String::from_utf8_lossy(&bytes[cut..]), format);
        entries.retain(|entry| filter.accepts(entry));
        entries.append(found);
        *found = fold(entries);
        bytes.truncate(cut);
        rest = bytes;
        end = start;
    }
    Ok(())
}

/// Onde começa o primeiro registro inteiro. A primeira linha do bloco pode estar pela metade.
fn first_entry(bytes: &[u8], format: Format) -> usize {
    let mut at = 0;
    while let Some(line_end) = bytes[at..].iter().position(|b| *b == b'\n') {
        at += line_end + 1;
        let end = bytes[at..].iter().position(|b| *b == b'\n').map_or(bytes.len(), |end| at + end);
        if format.header(&String::from_utf8_lossy(&bytes[at..end])).is_some() {
            return at;
        }
    }
    bytes.len()
}

/// Quem escreveu o arquivo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Ours,
    Chromium,
}

impl Format {
    pub fn of(path: &Path) -> Self {
        if path.file_stem().is_some_and(|name| name == CEF) { Self::Chromium } else { Self::Ours }
    }

    fn header(self, line: &str) -> Option<Entry> {
        match self {
            Self::Ours => ours(line),
            Self::Chromium => chromium(line),
        }
    }
}

/// Os registros de um texto. As linhas antes do primeiro cabeçalho não têm dono e ficam de fora.
pub fn parse(text: &str, format: Format) -> Vec<Entry> {
    let mut out: Vec<Entry> = Vec::new();
    for line in text.lines() {
        if let Some(entry) = format.header(line) {
            out.push(entry);
        } else if let Some(last) = out.last_mut() {
            last.text.push('\n');
            last.text.push_str(line.strip_prefix(INDENT).unwrap_or(line));
        }
    }
    out
}

/// `2026-12-31T15:18:14.151447Z  WARN av_core::manager: texto`.
fn ours(line: &str) -> Option<Entry> {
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

/// Acompanha um arquivo que cresce, também depois de ele girar (`av daemon logs -f`). O arquivo fica aberto: o fim do que girou
/// ainda sai dele, antes de passar ao novo.
pub struct Follow {
    path: PathBuf,
    open: Option<(std::fs::File, u64)>,
}

impl Follow {
    /// A partir do fim de agora.
    pub fn from_end(path: &Path) -> Self {
        let open = std::fs::File::open(path).ok().and_then(|file| {
            let end = file.metadata().ok()?.len();
            Some((file, end))
        });
        Self { path: path.to_owned(), open }
    }

    /// Os registros inteiros que chegaram desde a última leitura.
    pub fn read_new(&mut self) -> Vec<Entry> {
        let mut out = self.read_open();
        // O arquivo do caminho é menor do que o já lido: é outro.
        let now = std::fs::metadata(&self.path).map(|m| m.len());
        let replaced = match (&self.open, now) {
            (Some((_, at)), Ok(now)) => now < *at,
            (None, Ok(_)) => true,
            (_, Err(_)) => false,
        };
        if replaced {
            // O que chegou ao antigo entre a leitura e a conferência.
            out.append(&mut self.read_open());
            self.open = std::fs::File::open(&self.path).ok().map(|file| (file, 0));
            out.append(&mut self.read_open());
        }
        out
    }

    fn read_open(&mut self) -> Vec<Entry> {
        let Some((file, at)) = &mut self.open else { return Vec::new() };
        let mut bytes = Vec::new();
        if file.seek(SeekFrom::Start(*at)).is_err() || file.read_to_end(&mut bytes).is_err() {
            return Vec::new();
        }
        // Uma linha pela metade espera a próxima leitura.
        let whole = bytes.iter().rposition(|b| *b == b'\n').map_or(0, |end| end + 1);
        *at += whole as u64;
        parse(&String::from_utf8_lossy(&bytes[..whole]), Format::of(&self.path))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOG: &str = "resto de uma linha cortada\n\
        2026-12-31T15:18:14.151447Z  INFO av_core::manager::presets: 4 preset(s) criados\n\
        2026-12-31T15:18:15.000000Z  WARN av_core::manager::runner: a tarefa falhou: rede task=57b6\n\
        2026-12-31T15:18:16.000000Z ERROR av_daemon::logging: pânico: índice fora\n     0: std::backtrace\n     1: av_core::x\n\
        2026-12-31T15:18:17.000000Z  INFO av_daemon: desligamento pedido pela API\n";

    fn all() -> Filter {
        Filter { level: Level::Trace, text: String::new(), limit: 100 }
    }

    fn write(path: &Path, text: &str) {
        std::fs::write(path, text).unwrap();
    }

    #[test]
    fn le_os_registros_e_junta_o_rastro_do_panico() {
        let entries = parse(LOG, Format::Ours);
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
    fn a_busca_vai_ate_a_primeira_linha_de_um_arquivo_grande() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("daemon.log");
        let filler = |n: u32| format!("2026-12-31T11:00:00Z  INFO a: recheio {n} {}\n", "x".repeat(200));
        let mut text = String::from("2026-12-31T10:00:00Z  WARN a: a tarefa 57b64806 falhou\n  0: rastro\n");
        (0..20_000).for_each(|n| text.push_str(&filler(n)));
        assert!(text.len() as u64 > 3 * BLOCK);
        write(&path, &text);
        write(&older(&path, 1), "2026-12-31T09:00:00Z  WARN a: aviso mais velho\n");
        let found = tail(&path, &Filter { text: "57b64806".into(), ..all() });
        assert_eq!(found.iter().map(|e| e.text.as_str()).collect::<Vec<_>>(), ["a tarefa 57b64806 falhou\n0: rastro"]);
        let warns = tail(&path, &Filter { level: Level::Warn, limit: 1, ..all() });
        assert!(warns[0].text.contains("57b64806"), "o último aviso, e não um do arquivo anterior: {warns:?}");
        // Nenhuma linha se perde nem se repete na emenda dos blocos.
        let every = tail(&path, &Filter { limit: 50_000, ..all() });
        assert_eq!(every.len(), 20_002);
        assert!(every[2..].iter().enumerate().all(|(n, e)| e.text.starts_with(&format!("recheio {n} "))));
    }

    #[test]
    fn junta_o_app_e_o_daemon_pela_hora() {
        let dir = tempfile::tempdir().unwrap();
        write(&dir.path().join("app.log"), "2026-12-31T10:00:00Z  INFO a: app 1\n2026-12-31T10:00:02Z  INFO a: app 2\n");
        write(&dir.path().join("daemon.log"), "2026-12-31T10:00:01Z  WARN d: daemon 1\n");
        let texts = |limit| tail_both(dir.path(), &Filter { limit, ..all() }).into_iter().map(|e| e.text).collect::<Vec<_>>();
        assert_eq!(texts(10), ["app 1", "daemon 1", "app 2"]);
        assert_eq!(texts(2), ["daemon 1", "app 2"]);
    }

    #[test]
    fn um_texto_de_fora_nao_se_passa_por_outro_registro() {
        let log = "2026-12-31T10:00:00Z  WARN a: a tarefa falhou: build\n  [ERROR] Failed to execute goal\n  2026-12-31T10:00:00Z ERROR x: y\n";
        let entries = parse(log, Format::Ours);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].text, "a tarefa falhou: build\n[ERROR] Failed to execute goal\n2026-12-31T10:00:00Z ERROR x: y");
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
        // Chega mais uma antes de girar: ela sai do arquivo antigo.
        std::io::Write::write_all(&mut file, b"2026-12-31T10:00:03Z  INFO a: antes de girar\n").unwrap();
        std::fs::rename(&path, older(&path, 1)).unwrap();
        write(&path, "2026-12-31T10:01:00Z  INFO a: outro arquivo\n");
        assert_eq!(follow.read_new().iter().map(|e| e.text.as_str()).collect::<Vec<_>>(), ["antes de girar", "outro arquivo"]);
    }
}
