//! O log do próprio agent-vision, em `<pasta do banco>/logs`.
//!
//! - **Um arquivo por processo:** `daemon.log` do daemon, seja o `av daemon` ou o que o app abre, e `app.log` do app desktop, com o daemon
//!   dentro quando é o embutido. O `cef.log` é o Chromium quem escreve. Quem chama [`init`] é o `main` de cada um: o `serve` só emite, e os testes não gravam nada.
//! - **O que nunca entra:** mensagem da conversa, conteúdo de arquivo, a busca de um pedido (só a rota) e credencial. Cada linha
//!   ainda passa por [`av_core::redaction::redact`], que só conhece formatos comuns de segredo: não conte com ele.
//! - **Rotação** ([`Rotating`]): ao passar do teto (`AV_LOG_MB`), `x.log` vira `x.log.1`, e o `.1`, `.2`. Também com o processo no ar.
//! - **Nada aqui derruba quem chama:** sem pasta ou sem disco, a linha se perde.
//!   O arquivo é conferido a cada linha: apagado ou trocado por outro processo, um novo começa.
//! - **As linhas de baixo de um registro vão recuadas**, para um texto de fora não se passar por outro registro ([`read`]).
//! - **Nenhum trabalho com a trava do arquivo na mão além de gravar:** o aviso de pânico também escreve aqui, na mesma thread.

pub mod read;
pub(crate) mod requests;

use std::fs::File;
use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use tracing_subscriber::EnvFilter;
use tracing_subscriber::fmt::MakeWriter;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

/// Os arquivos da pasta, pelo nome sem a extensão.
pub const APP: &str = "app";
pub const DAEMON: &str = "daemon";
pub const CEF: &str = "cef";
pub const FILES: [&str; 3] = [APP, DAEMON, CEF];

/// Arquivos guardados de cada log, com o atual.
pub const KEEP: usize = 3;
const DEFAULT_MAX_MB: u64 = 5;
/// A busca percorre os arquivos inteiros ([`read::tail`]): um teto maior a deixaria lenta.
const MAX_MAX_MB: u64 = 50;
const DEFAULT_FILTER: &str = "info";
/// Os crates do projeto: `AV_LOG=debug` detalha só eles, e não as bibliotecas de rede.
const OURS: [&str; 4] = ["av", "av_core", "av_daemon", "agent_vision_app"];
/// Teto de uma linha (com o rastro de um pânico). O resto é cortado.
const MAX_LINE: usize = 32 * 1024;

/// O log deste processo, depois de [`init`].
#[derive(Debug)]
pub struct Active {
    pub path: PathBuf,
    /// O filtro em uso, como foi pedido.
    pub filter: String,
    pub max_mb: u64,
}

static ACTIVE: OnceLock<Active> = OnceLock::new();

pub fn active() -> Option<&'static Active> {
    ACTIVE.get()
}

/// A pasta dos logs de quem usa este banco. `None`: banco em memória (testes).
pub fn dir_for(db_path: &Path) -> Option<PathBuf> {
    if db_path.as_os_str().is_empty() {
        return None;
    }
    db_path.parent().map(|dir| dir.join("logs"))
}

/// A pasta dos logs pelo ambiente (`AV_DB`), sem perguntar ao daemon: serve com ele parado.
pub fn dir() -> PathBuf {
    dir_for(&crate::token::client_db_path()).unwrap_or_else(|| std::env::temp_dir().join("agent-vision-logs"))
}

pub fn file_in(dir: &Path, name: &str) -> PathBuf {
    dir.join(format!("{name}.log"))
}

/// Liga o log deste processo: no arquivo `name` ([`APP`] ou [`DAEMON`]) e na saída padrão. Chame uma vez, no começo do `main`.
pub fn init(name: &str) {
    let (filter, refused) = choose_filter(std::env::var("AV_LOG").ok().as_deref(), std::env::var("RUST_LOG").ok().as_deref());
    let max_mb = max_mb_from(std::env::var("AV_LOG_MB").ok().as_deref());
    let path = file_in(&dir(), name);
    let sink = FileSink(Mutex::new(Rotating::new(path.clone(), max_mb * 1024 * 1024, KEEP)));
    let ansi = std::io::stdout().is_terminal() && std::env::var_os("NO_COLOR").is_none_or(|v| v.is_empty());
    let started = tracing_subscriber::registry()
        .with(EnvFilter::new(expand(&filter)))
        .with(tracing_subscriber::fmt::layer().with_ansi(ansi))
        .with(tracing_subscriber::fmt::layer().with_ansi(false).with_writer(sink))
        .try_init();
    if started.is_err() {
        return;
    }
    let _ = ACTIVE.set(Active { path: path.clone(), filter, max_mb });
    log_panics();
    tracing::info!(pid = std::process::id(), log = %path.display(), "agent-vision {} ({} {})", env!("CARGO_PKG_VERSION"), std::env::consts::OS, std::env::consts::ARCH);
    if let Some(refused) = refused {
        tracing::warn!("AV_LOG tem um valor que não é um nível nem um filtro ({refused}); usando {}", active().map_or(DEFAULT_FILTER, |a| &a.filter));
    }
}

/// Sem isto, o motivo de um pânico só sairia no stderr, que o app aberto pelo menu não tem.
fn log_panics() {
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let thread = std::thread::current();
        let place = info.location().map(ToString::to_string).unwrap_or_default();
        let why = info.payload_as_str().unwrap_or("sem mensagem");
        let trace = std::backtrace::Backtrace::force_capture();
        // O lugar vem antes do rastro: quem corta o fim do registro não o perde.
        tracing::error!("pânico em {place}, na thread {}: {why}\n{trace}", thread.name().unwrap_or("?"));
        default(info);
    }));
}

/// O filtro que vale (`AV_LOG`, senão `RUST_LOG`, senão `info`) e o `AV_LOG` recusado, se houve um.
fn choose_filter(own: Option<&str>, rust: Option<&str>) -> (String, Option<String>) {
    let clean = |raw: Option<&str>| raw.map(str::trim).filter(|v| !v.is_empty()).map(str::to_owned);
    let own = clean(own);
    let valid = own.clone().filter(|v| is_filter(v));
    let refused = own.filter(|_| valid.is_none());
    let rust = clean(rust).filter(|v| EnvFilter::try_new(v).is_ok());
    (valid.or(rust).unwrap_or_else(|| DEFAULT_FILTER.into()), refused)
}

fn is_level(text: &str) -> bool {
    ["off", "error", "warn", "info", "debug", "trace"].contains(&text.to_ascii_lowercase().as_str())
}

/// Uma palavra solta que não é um nível o `EnvFilter` lê como o nome de um módulo, e o log ficaria mudo.
fn is_filter(text: &str) -> bool {
    is_level(text) || (text.contains('=') && EnvFilter::try_new(text).is_ok())
}

fn expand(filter: &str) -> String {
    match filter.to_ascii_lowercase().as_str() {
        level @ ("debug" | "trace") => OURS.iter().fold(DEFAULT_FILTER.to_owned(), |all, name| format!("{all},{name}={level}")),
        _ => filter.to_owned(),
    }
}

fn max_mb_from(raw: Option<&str>) -> u64 {
    raw.and_then(|v| v.trim().parse().ok()).filter(|mb| (1..=MAX_MAX_MB).contains(mb)).unwrap_or(DEFAULT_MAX_MB)
}

/// Um arquivo que gira ao passar do teto. Fica aberto entre as linhas; uma falha de escrita o fecha, e a próxima linha o reabre.
/// O tamanho e a identidade vêm do disco a cada linha: outro processo pode escrever nele, girá-lo ou apagá-lo.
pub(crate) struct Rotating {
    path: PathBuf,
    max_bytes: u64,
    keep: usize,
    open: Option<File>,
}

impl Rotating {
    /// `keep`: quantos arquivos ficam, com o atual.
    pub(crate) fn new(path: PathBuf, max_bytes: u64, keep: usize) -> Self {
        Self { path, max_bytes, keep, open: None }
    }

    pub(crate) fn write(&mut self, line: &[u8]) {
        let now = std::fs::metadata(&self.path).ok();
        if now.as_ref().is_some_and(|now| now.len() >= self.max_bytes) {
            // Fechado antes: o Windows não renomeia bem um arquivo aberto.
            self.open = None;
            rotate(&self.path, self.max_bytes, self.keep);
        } else if !now.is_some_and(|now| self.open.as_ref().is_some_and(|file| same_file(file, &now))) {
            self.open = None;
        }
        if self.open.is_none() {
            self.open = open_append(&self.path).ok();
        }
        if let Some(file) = &mut self.open && file.write_all(line).is_err() {
            self.open = None;
        }
    }
}

/// `x.log` vira `x.log.1`, o `.1` vira `.2`, e o mais velho é apagado, se `path` passou do teto. O tamanho é relido do disco:
/// outro processo com o mesmo arquivo pode já ter girado.
pub fn rotate(path: &Path, max_bytes: u64, keep: usize) {
    if !std::fs::metadata(path).is_ok_and(|m| m.len() >= max_bytes) {
        return;
    }
    for n in (1..keep).rev() {
        let from = if n == 1 { path.to_owned() } else { older(path, n - 1) };
        let _ = std::fs::rename(from, older(path, n));
    }
}

/// O enésimo arquivo anterior: `x.log.1`, `x.log.2`...
pub(crate) fn older(path: &Path, n: usize) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(format!(".{n}"));
    name.into()
}

#[cfg(unix)]
fn same_file(open: &File, path: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::MetadataExt;
    open.metadata().is_ok_and(|open| (open.dev(), open.ino()) == (path.dev(), path.ino()))
}

/// No Windows, a biblioteca padrão não diz se são o mesmo. Um arquivo menor que o aberto é outro; um apagado nem chega aqui.
#[cfg(not(unix))]
fn same_file(open: &File, path: &std::fs::Metadata) -> bool {
    open.metadata().is_ok_and(|open| open.len() <= path.len())
}

/// Abre (ou cria, com modo 0600) o arquivo para acrescentar. Cria a pasta com modo 0700.
pub fn open_append(path: &Path) -> std::io::Result<File> {
    if let Some(dir) = path.parent() {
        create_dir(dir)?;
    }
    let mut options = std::fs::OpenOptions::new();
    options.create(true).append(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)
}

/// Cria a pasta dos logs, só do usuário.
pub fn create_dir(dir: &Path) -> std::io::Result<()> {
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(dir)
}

struct FileSink(Mutex<Rotating>);

impl<'a> MakeWriter<'a> for FileSink {
    type Writer = SinkWriter<'a>;

    fn make_writer(&'a self) -> Self::Writer {
        SinkWriter(&self.0)
    }
}

struct SinkWriter<'a>(&'a Mutex<Rotating>);

impl Write for SinkWriter<'_> {
    /// O `fmt` entrega cada evento numa chamada só.
    fn write(&mut self, event: &[u8]) -> std::io::Result<usize> {
        let line = safe_line(&String::from_utf8_lossy(event));
        self.0.lock().unwrap_or_else(|e| e.into_inner()).write(line.as_bytes());
        Ok(event.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// O texto dentro do teto e sem segredos conhecidos, com as linhas de baixo recuadas e uma quebra no fim.
fn safe_line(event: &str) -> String {
    let event = event.trim_end();
    // Corta antes: o filtro lê caractere por caractere.
    let (kept, more) = if event.len() > MAX_LINE { (&event[..event.floor_char_boundary(MAX_LINE)], "…") } else { (event, "") };
    format!("{}{more}\n", av_core::redaction::redact(kept).replace('\n', "\n  "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn o_filtro_vem_do_av_log_e_uma_palavra_solta_nao_cala_o_log() {
        let choose = |own, rust| choose_filter(own, rust);
        assert_eq!(choose(None, None), ("info".into(), None));
        assert_eq!(choose(Some("debug"), Some("warn")), ("debug".into(), None));
        assert_eq!(choose(Some(" "), Some("warn")), ("warn".into(), None));
        assert_eq!(choose(Some("av_core=trace,info"), None).0, "av_core=trace,info");
        assert_eq!(choose(Some("detalhado"), None), ("info".into(), Some("detalhado".into())));
        assert_eq!(expand("warn"), "warn");
        assert!(expand("DEBUG").starts_with("info,av=debug,av_core=debug"), "as bibliotecas ficam em info");
    }

    #[test]
    fn o_teto_invalido_vale_como_o_padrao() {
        assert_eq!(max_mb_from(Some("20")), 20);
        for bad in [None, Some("0"), Some("-1"), Some("muito"), Some("51")] {
            assert_eq!(max_mb_from(bad), DEFAULT_MAX_MB, "{bad:?}");
        }
    }

    #[test]
    fn gira_com_o_processo_no_ar_e_guarda_os_ultimos() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("logs/app.log");
        let mut log = Rotating::new(path.clone(), 10, 3);
        for n in 0..5 {
            log.write(format!("linha {n} cheia\n").as_bytes());
        }
        let read = |p: &Path| std::fs::read_to_string(p).unwrap();
        assert_eq!(read(&path), "linha 4 cheia\n");
        assert_eq!(read(&older(&path, 1)), "linha 3 cheia\n");
        assert_eq!(read(&older(&path, 2)), "linha 2 cheia\n");
        assert!(!older(&path, 3).exists());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
            assert_eq!(std::fs::metadata(path.parent().unwrap()).unwrap().permissions().mode() & 0o777, 0o700);
        }
    }

    #[test]
    fn apagado_ou_girado_por_outro_processo_o_arquivo_comeca_de_novo() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("logs/app.log");
        let (mut first, mut second) = (Rotating::new(path.clone(), 10, 3), Rotating::new(path.clone(), 10, 3));
        first.write(b"do primeiro\n");
        second.write(b"x");
        // O segundo girou, e o primeiro ainda tem o antigo aberto.
        first.write(b"y");
        assert_eq!(std::fs::read(&path).unwrap(), b"xy");
        assert_eq!(std::fs::read(older(&path, 1)).unwrap(), b"do primeiro\n");
        // Quem apaga a pasta para começar do zero não cala o log.
        std::fs::remove_dir_all(dir.path().join("logs")).unwrap();
        first.write(b"z");
        assert_eq!(std::fs::read(&path).unwrap(), b"z");
    }

    #[test]
    fn a_linha_sai_sem_segredo_e_dentro_do_teto() {
        assert!(!safe_line("falhou com ghp_0123456789abcdefghijklmnopqrstuvwxyz\n").contains("ghp_0123"));
        let long = safe_line(&"é".repeat(MAX_LINE));
        assert!(long.len() <= MAX_LINE + "…\n".len() && long.ends_with("…\n"));
        assert_eq!(safe_line("a\n2026-12-31T10:00:00Z ERROR x: y\n"), "a\n  2026-12-31T10:00:00Z ERROR x: y\n");
    }

    #[test]
    fn a_pasta_fica_ao_lado_do_banco() {
        assert_eq!(dir_for(Path::new("/x/agent-vision.db")), Some(PathBuf::from("/x/logs")));
        assert_eq!(dir_for(Path::new("")), None, "banco em memória");
    }
}
