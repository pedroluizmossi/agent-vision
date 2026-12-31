//! O log do próprio agent-vision (`av daemon logs`).

use av_daemon::logging::read::{Entry, Level};
use owo_colors::OwoColorize;

use super::{local, strip};

/// Um registro: quando, o nível, o texto e o módulo. O texto vem de um arquivo e pode citar a saída de uma CLI: sai sem escapes.
pub fn log_entry(entry: &Entry) -> String {
    let at = entry.at.map(|at| format!("{} ", local(at))).unwrap_or_default();
    let level = match entry.level {
        Level::Error => "erro".red().to_string(),
        Level::Warn => "aviso".yellow().to_string(),
        Level::Info => "info".blue().to_string(),
        Level::Debug | Level::Trace => "detalhe".dimmed().to_string(),
    };
    let count = if entry.count > 1 { format!(" ({}x)", entry.count) } else { String::new() };
    let text = entry.text.lines().map(strip).collect::<Vec<_>>().join("\n  ");
    format!("{}{level}{count} {text} {}", at.dimmed(), strip(&entry.target).dimmed())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mostra_o_nivel_a_conta_e_o_texto_sem_escapes() {
        let entry = Entry { at: None, level: Level::Warn, target: "tile_manager.cc:1".into(), text: "limite\u{1b}[31m passou\n   0: rastro".into(), count: 7260 };
        assert_eq!(strip(&log_entry(&entry)), "aviso (7260x) limite passou\n     0: rastro tile_manager.cc:1");
    }
}
