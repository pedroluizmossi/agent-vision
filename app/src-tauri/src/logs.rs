//! O que o app põe no próprio log (`app.log`, `av_daemon::logging`), além do que o daemon embutido já escreve.
//!
//! - **A interface conta os erros e as travadas dela** por [`ui_report`] (`src/lib/ui-log.ts`). Até ela avisar que abriu, vale o console
//!   do Chromium ([`ui_window`]): é o que explica uma janela em branco. Depois, o console fica de fora, porque uma biblioteca pode
//!   escrever nele um trecho da conversa.
//! - **Só a janela do app:** o console das abas do Navegador é dos sites e não entra.
//! - **Uma página que cai** avisa por [`page_ended`]. O processo de GPU não avisa ninguém: [`watch_usage`] nota que ele sumiu.
//! - **O consumo** sai a cada `AV_LOG_USAGE_SECS` ([`watch_usage`]), com leituras baratas: a conta exata da aba Sistema
//!   (`smaps_rollup`) seguraria a memória de um processo grande enquanto o lê.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use av_core::redaction::{clip, redact};
use av_daemon::logging;
use serde::Deserialize;
use tauri::{App, Manager, Webview, WebviewWindow, WebviewWindowBuilder};
use tauri::webview::WebContentProcessTermination;
use tauri_runtime_cef::{ConsoleMessageLevel, WebviewWindowBuilderCefExt};

use crate::memory::{self, BucketKind, Process};

/// A interface já conta os próprios erros.
static UI_READY: AtomicBool = AtomicBool::new(false);
/// O app está fechando: os processos do Chromium somem porque é a hora deles.
static CLOSING: AtomicBool = AtomicBool::new(false);

const MAX_TEXT: usize = 8 * 1024;
const DEFAULT_USAGE_SECS: u64 = 60;
/// De quanto em quanto tempo o processo de GPU é conferido.
const TICK: Duration = Duration::from_secs(5);
/// Sem um processo de GPU à vista, quando procurar de novo.
const LOOK: Duration = Duration::from_secs(60);
/// Abaixo disto, o processo entra na soma dos outros. O de GPU aparece sempre.
const SHOWN_BYTES: u64 = 100 * 1024 * 1024;
const SHOWN_CPU: f64 = 10.0;

/// Onde o Chromium escreve o log dele. Ele não gira o arquivo: quem gira é o app, ao abrir.
pub fn cef_file() -> std::path::PathBuf {
    let dir = logging::dir();
    let file = logging::file_in(&dir, logging::CEF);
    let _ = logging::create_dir(&dir);
    logging::rotate(&file, logging::active().map_or(5, |log| log.max_mb) * 1024 * 1024, logging::KEEP);
    file
}

/// A janela do app, a do `tauri.conf.json` (com `create: false`), com o console à vista até a interface abrir.
/// `color`: a do tema (`look.rs`), para ela não nascer branca.
pub fn ui_window(app: &App, color: Option<tauri::window::Color>) -> tauri::Result<WebviewWindow> {
    let config = app.config().app.windows.first().ok_or(tauri::Error::WindowNotFound)?;
    let mut builder = WebviewWindowBuilder::from_config(app, config)?;
    if let Some(color) = color {
        builder = builder.background_color(color);
    }
    let window = builder
        .visible(false)
        .on_console_message(|message| {
            let failed = matches!(message.level, ConsoleMessageLevel::Error | ConsoleMessageLevel::Fatal);
            if failed && !UI_READY.load(Ordering::Relaxed) {
                tracing::error!(source = %message.source, line = message.line, "erro antes de a interface abrir: {}", safe(&message.message));
            }
        })
        .build()?;
    if let Err(e) = window.set_icon(app.state::<crate::app_icon::AppIcon>().image()) {
        tracing::warn!("não deu para pôr o ícone da janela: {e}");
    }
    crate::look::show_when_ready(&window);
    Ok(window)
}

fn safe(text: &str) -> String {
    clip(&redact(text), MAX_TEXT)
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// A interface abriu e passa a contar os erros por aqui.
    Ready,
    Error,
    Freeze,
}

/// A interface conta um erro ou uma travada. `place`: a tela em que aconteceu.
#[tauri::command]
pub fn ui_report(kind: Kind, message: String, place: String) {
    let (message, place) = (safe(&message), clip(&place, 200));
    match kind {
        Kind::Ready => {
            UI_READY.store(true, Ordering::Relaxed);
            tracing::info!("a interface abriu");
        }
        Kind::Error => tracing::error!(place, "erro na interface: {message}"),
        Kind::Freeze => tracing::warn!(place, "a interface travou: {message}"),
    }
}

/// Abre a pasta dos logs no gerenciador de arquivos.
#[tauri::command]
pub fn open_logs() -> Result<(), String> {
    let dir = logging::dir();
    logging::create_dir(&dir).map_err(|e| format!("não deu para criar a pasta dos logs: {e}"))?;
    crate::links::open(dir.as_os_str()).map_err(|e| format!("não deu para abrir a pasta dos logs: {e}"))
}

/// O processo de uma página terminou sozinho. O texto do erro (`error_string`) fica de fora: pode trazer dados do site.
pub fn page_ended(webview: &Webview, end: &WebContentProcessTermination) {
    if CLOSING.load(Ordering::Relaxed) {
        return;
    }
    let (reason, code) = (end.reason, end.error_code);
    match webview.label() {
        "main" => tracing::error!(?reason, code, "a página do app caiu"),
        tab => tracing::warn!(?reason, code, tab, "a página de uma aba do Navegador caiu"),
    }
}

pub fn closing() {
    CLOSING.store(true, Ordering::Relaxed);
}

fn usage_secs(raw: Option<&str>) -> u64 {
    raw.and_then(|v| v.trim().parse().ok()).unwrap_or(DEFAULT_USAGE_SECS)
}

/// Escreve o consumo de tempos em tempos e avisa quando o processo de GPU some (só no Linux, onde dá para saber qual ele é).
pub fn watch_usage() {
    let every = Duration::from_secs(usage_secs(std::env::var("AV_LOG_USAGE_SECS").ok().as_deref()));
    let watch = move || {
        let mut meter = Meter::default();
        let mut gpu: Option<Process> = None;
        let (mut line_at, mut look_at) = (Instant::now() + TICK, Instant::now() + TICK);
        loop {
            std::thread::sleep(TICK);
            if CLOSING.load(Ordering::Relaxed) {
                return;
            }
            let now = Instant::now();
            if let Some(gone) = gpu.take_if(|gpu| !memory::alive(gpu.pid)) {
                tracing::error!(pid = gone.pid, "o processo de GPU caiu; na última leitura ele tinha {}", megabytes(gone.rss_bytes));
                look_at = now;
            }
            let due = !every.is_zero() && now >= line_at;
            // Entre uma linha e outra, só confere se ele está vivo.
            if !due && (gpu.is_some() || now < look_at) {
                continue;
            }
            let processes = memory::processes();
            gpu = processes.iter().find(|p| p.kind == BucketKind::Gpu).copied();
            look_at = now + LOOK;
            if due {
                line_at = now + every;
                tracing::info!("consumo: {}", meter.read(processes, now));
            }
        }
    };
    if let Err(e) = std::thread::Builder::new().name("consumo".into()).spawn(watch) {
        tracing::warn!("o consumo do app não vai para o log: {e}");
    }
}

/// A leitura anterior, de onde sai a CPU do intervalo.
#[derive(Default)]
struct Meter {
    last: Option<(Instant, HashMap<u32, u64>)>,
}

impl Meter {
    /// O consumo numa linha: o total e os processos que pesam, do maior para o menor.
    fn read(&mut self, mut processes: Vec<Process>, now: Instant) -> String {
        let before = self.last.replace((now, processes.iter().map(|p| (p.pid, p.cpu_micros)).collect()));
        // Em porcentagem de um núcleo. Um processo novo gastou todo o tempo dele neste intervalo.
        let cpu = |p: &Process| {
            let (at, times) = before.as_ref()?;
            let spent = p.cpu_micros.checked_sub(times.get(&p.pid).copied().unwrap_or(0))?;
            let wall = now.duration_since(*at).as_micros() as f64;
            (wall > 0.0).then_some(spent as f64 / wall * 100.0)
        };
        processes.sort_by_key(|p| std::cmp::Reverse(p.rss_bytes));
        let text = |bytes: u64, cpu: Option<f64>| match cpu {
            Some(cpu) => format!("{} e {cpu:.0}% de CPU", megabytes(bytes)),
            None => megabytes(bytes),
        };
        let sum = |list: &[&Process]| {
            let spent: Vec<f64> = list.iter().filter_map(|p| cpu(p)).collect();
            text(list.iter().map(|p| p.rss_bytes).sum(), (!spent.is_empty()).then(|| spent.iter().sum()))
        };
        let (shown, rest): (Vec<&Process>, Vec<&Process>) =
            processes.iter().partition(|p| p.kind == BucketKind::Gpu || p.rss_bytes >= SHOWN_BYTES || cpu(p).is_some_and(|cpu| cpu >= SHOWN_CPU));
        let mut parts = vec![format!("total {}", sum(&processes.iter().collect::<Vec<_>>()))];
        parts.extend(shown.iter().map(|p| format!("{} [{}] {}", name(p.kind), p.pid, text(p.rss_bytes, cpu(p)))));
        if !rest.is_empty() {
            parts.push(format!("outros {} processos {}", rest.len(), sum(&rest)));
        }
        parts.join("; ")
    }
}

fn name(kind: BucketKind) -> &'static str {
    match kind {
        BucketKind::Main => "principal",
        BucketKind::Renderer => "página",
        BucketKind::Gpu => "GPU",
        BucketKind::Helper => "auxiliar",
    }
}

fn megabytes(bytes: u64) -> String {
    format!("{} MB", bytes / (1024 * 1024))
}

#[cfg(test)]
mod tests {
    use super::*;

    const MB: u64 = 1024 * 1024;

    fn process(pid: u32, kind: BucketKind, mb: u64, cpu_secs: u64) -> Process {
        Process { pid, kind, rss_bytes: mb * MB, cpu_micros: cpu_secs * 1_000_000 }
    }

    #[test]
    fn a_linha_mostra_quem_pesa_e_soma_o_resto() {
        let mut meter = Meter::default();
        let start = Instant::now();
        let first = vec![process(1, BucketKind::Main, 300, 5), process(2, BucketKind::Gpu, 2_000, 10), process(3, BucketKind::Helper, 20, 1)];
        assert_eq!(meter.read(first, start), "total 2320 MB; GPU [2] 2000 MB; principal [1] 300 MB; outros 1 processos 20 MB");

        // Um minuto depois: a GPU usou um núcleo inteiro, e uma página nova, pequena, usou meio.
        let later = vec![
            process(1, BucketKind::Main, 300, 5), process(2, BucketKind::Gpu, 21_000, 70), process(3, BucketKind::Helper, 20, 1),
            process(4, BucketKind::Renderer, 50, 30),
        ];
        assert_eq!(
            meter.read(later, start + Duration::from_secs(60)),
            "total 21370 MB e 150% de CPU; GPU [2] 21000 MB e 100% de CPU; principal [1] 300 MB e 0% de CPU; \
             página [4] 50 MB e 50% de CPU; outros 1 processos 20 MB e 0% de CPU"
        );
    }

    #[test]
    fn o_intervalo_do_consumo_aceita_zero_para_desligar() {
        assert_eq!(usage_secs(None), DEFAULT_USAGE_SECS);
        assert_eq!(usage_secs(Some("0")), 0);
        assert_eq!(usage_secs(Some("muito")), DEFAULT_USAGE_SECS);
    }

    /// Com a janela criada pelo Tauri, o console dela não chegaria a [`ui_window`], e o app abriria duas.
    #[test]
    fn quem_cria_a_janela_e_o_app() {
        let config: serde_json::Value = serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        let windows = config["app"]["windows"].as_array().unwrap();
        assert_eq!(windows.len(), 1);
        assert_eq!(windows[0]["create"], false);
    }
}
